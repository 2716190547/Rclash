#import <Foundation/Foundation.h>
#import <NetworkExtension/NetworkExtension.h>

// No profile contents or controller credentials go into system preferences.
static NETunnelProviderManager *manager;
static NSString *providerID(void) {
    return [NSBundle.mainBundle.bundleIdentifier stringByAppendingString:@".PacketTunnel"];
}

const char *rclash_vpn_directory(void) {
    static char *directory;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        @autoreleasepool {
            NSString *group = [@"group." stringByAppendingString:NSBundle.mainBundle.bundleIdentifier];
            NSURL *url = [NSFileManager.defaultManager containerURLForSecurityApplicationGroupIdentifier:group];
            if (url) directory = strdup(url.fileSystemRepresentation);
        }
    });
    return directory;
}

void rclash_vpn_observe(void (*changed)(bool)) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [NSNotificationCenter.defaultCenter addObserverForName:NEVPNStatusDidChangeNotification
            object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *note) {
                if (!manager || note.object != manager.connection) return;
                NEVPNStatus status = manager.connection.status;
                if (status == NEVPNStatusConnected || status == NEVPNStatusDisconnected ||
                    status == NEVPNStatusInvalid) changed(status == NEVPNStatusConnected);
            }];
    });
}

typedef void (^Result)(int, NSString *);
enum { Query, Start, Stop, Reload };

// Deliver stable states only. A start can still read Disconnected just after
// startTunnelWithOptions returns, before nesessionmanager starts the extension.
static void waitForVPN(NETunnelProviderSession *session, int action, int ticks, Result done) {
    NEVPNStatus status = session.status;
    BOOL off = status == NEVPNStatusInvalid || status == NEVPNStatusDisconnected;
    if (off && action != Start) { done(0, nil); return; }
    if (status == NEVPNStatusConnected && action != Stop) { done(1, nil); return; }
    if (action == Start && off && ticks < 170) {
        done(-1, @"VPN 扩展启动失败，请检查签名、共享容器和配置。");
        return;
    }
    if (!ticks) {
        if (action == Start) [session stopTunnel];
        done(-1, @"等待系统 VPN 状态超时");
        return;
    }
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 200 * NSEC_PER_MSEC),
                   dispatch_get_main_queue(), ^{
        waitForVPN(session, action, ticks - 1, done);
    });
}

static void start(NETunnelProviderManager *owner, Result done) {
    NETunnelProviderSession *session = (NETunnelProviderSession *)owner.connection;
    NSError *error = nil;
    if (![session startTunnelWithOptions:nil andReturnError:&error]) {
        done(-1, error.localizedDescription);
        return;
    }
    waitForVPN(session, Start, 180, done);
}

void rclash_vpn_request(int action, void *context, void (*reply)(void *, int, const char *)) {
    dispatch_async(dispatch_get_main_queue(), ^{
        __block BOOL completed = NO;
        Result done = ^(int state, NSString *detail) {
            if (completed) return;
            completed = YES;
            reply(context, state, detail.UTF8String);
        };
        [NETunnelProviderManager loadAllFromPreferencesWithCompletionHandler:
            ^(NSArray<NETunnelProviderManager *> *managers, NSError *error) {
            if (error) { done(-1, error.localizedDescription); return; }
            NETunnelProviderManager *owner = nil;
            for (NETunnelProviderManager *candidate in managers) {
                NETunnelProviderProtocol *proto = (NETunnelProviderProtocol *)candidate.protocolConfiguration;
                if ([proto.providerBundleIdentifier isEqual:providerID()]) { owner = candidate; break; }
            }
            manager = owner;
            if (action != Start && !owner) { done(0, nil); return; }
            NETunnelProviderSession *session = (NETunnelProviderSession *)owner.connection;
            if (action == Query || action == Stop) {
                if (action == Stop) [session stopTunnel];
                waitForVPN(session, action, 75, done);
                return;
            }
            if (action == Reload) {
                NSError *sendError = nil;
                NSData *request = [@"reload" dataUsingEncoding:NSUTF8StringEncoding];
                if (session.status != NEVPNStatusConnected ||
                    ![session sendProviderMessage:request returnError:&sendError responseHandler:^(NSData *answer) {
                        dispatch_async(dispatch_get_main_queue(), ^{
                            if ([answer isEqualToData:[@"ok" dataUsingEncoding:NSUTF8StringEncoding]]) done(1, nil);
                            else done(-1, @"VPN 扩展未能应用配置");
                        });
                    }]) {
                    done(-1, sendError.localizedDescription ?: @"VPN 没有连接");
                    return;
                }
                dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20 * NSEC_PER_SEC),
                               dispatch_get_main_queue(), ^{ done(-1, @"VPN 重载超时"); });
                return;
            }
            if (owner.enabled) { start(owner, done); return; }
            if (!owner) {
                owner = [NETunnelProviderManager new];
                NETunnelProviderProtocol *proto = [NETunnelProviderProtocol new];
                proto.providerBundleIdentifier = providerID();
                proto.serverAddress = @"Rclash";
                owner.protocolConfiguration = proto;
                owner.localizedDescription = @"Rclash";
                manager = owner;
            }
            owner.enabled = YES;
            [owner saveToPreferencesWithCompletionHandler:^(NSError *saveError) {
                if (saveError) { done(-1, saveError.localizedDescription); return; }
                [owner loadFromPreferencesWithCompletionHandler:^(NSError *loadError) {
                    if (loadError) done(-1, loadError.localizedDescription);
                    else start(owner, done);
                }];
            }];
        }];
    });
}
