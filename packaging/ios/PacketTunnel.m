#import <Foundation/Foundation.h>
#import <NetworkExtension/NetworkExtension.h>
#import <Network/Network.h>
#import <sys/uio.h>
#import <arpa/inet.h>
#import <fcntl.h>
#import <resolv.h>
#import <sys/socket.h>
#import <unistd.h>

// Linked only into the extension. scripts/concord-mobile-abi.rs checks the
// upstream signatures in the same build as libconcord_ios.a.
extern int32_t concord_start(const void *);
extern void concord_memory_pressure(int32_t);
extern uint64_t concord_open_callback(bool (*)(void *, const uint8_t *, size_t), void *, void (*)(void *));
extern int32_t concord_send(uint64_t, const uint8_t *, size_t);
extern uint64_t concord_adopt_fd(int32_t);
extern void concord_close(uint64_t);

static NSError *failure(NSString *stage) {
    return [NSError errorWithDomain:@"Rclash.PacketTunnel" code:1
        userInfo:@{NSLocalizedDescriptionKey: stage}];
}

// Calls run on a serial control queue. Deliveries arrive on Concord workers.
// A timed-out request must never acknowledge a later operation.
@interface Replies : NSObject
@property(nonatomic) uint64_t serial;
@property(nonatomic, strong) dispatch_semaphore_t pending;
@property(nonatomic, strong) NSDictionary *response;
@end
@implementation Replies
@end

static bool deliver(void *context, const uint8_t *bytes, size_t length) {
    @autoreleasepool {
        Replies *replies = (__bridge Replies *)context;
        NSData *data = [NSData dataWithBytesNoCopy:(void *)bytes length:length freeWhenDone:NO];
        id value = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![value isKindOfClass:NSDictionary.class]) return true;
        @synchronized (replies) {
            if (replies.pending && [value[@"id"] isEqual:@(replies.serial)]) {
                replies.response = value;
                dispatch_semaphore_signal(replies.pending);
            }
        }
        return true;
    }
}
static void releaseReplies(void *context) {
    (void)CFBridgingRelease(context);
}

// Read the network's own resolvers before installing our DNS route.
static NSArray *networkDNS(void) {
    struct __res_state state = {0};
    NSMutableArray *servers = [NSMutableArray array];
    if (res_ninit(&state) != 0) return servers;
    union res_sockaddr_union addresses[MAXNS] = {0};
    int count = res_getservers(&state, addresses, MAXNS);
    for (int i = 0; i < MIN(count, MAXNS); ++i) {
        char host[INET6_ADDRSTRLEN];
        int family = addresses[i].sin.sin_family;
        if (family == AF_INET && inet_ntop(family, &addresses[i].sin.sin_addr, host, sizeof(host)))
            if (strcmp(host, "172.19.0.2") != 0)
                [servers addObject:[NSString stringWithFormat:@"%s:53", host]];
        if (family == AF_INET6 && inet_ntop(family, &addresses[i].sin6.sin6_addr, host, sizeof(host)))
            [servers addObject:[NSString stringWithFormat:@"[%s]:53", host]];
    }
    res_ndestroy(&state);
    return servers;
}

@interface PacketTunnel : NEPacketTunnelProvider
@end

@implementation PacketTunnel {
    dispatch_queue_t _control;
    dispatch_queue_t _packets;
    dispatch_source_t _reader;
    dispatch_source_t _pressure;
    nw_path_monitor_t _monitor;
    Replies *_replies;
    uint64_t _session;
    NSUInteger _generation;
    BOOL _tunnel;
    NSString *_home;
}

- (instancetype)init {
    if ((self = [super init])) {
        _control = dispatch_queue_create("com.rclash.tunnel.control", DISPATCH_QUEUE_SERIAL);
        _packets = dispatch_queue_create("com.rclash.tunnel.packets", DISPATCH_QUEUE_SERIAL);
    }
    return self;
}

- (NSDictionary *)call:(NSString *)method params:(NSDictionary *)params {
    dispatch_semaphore_t wait = dispatch_semaphore_create(0);
    uint64_t serial;
    @synchronized (_replies) {
        serial = ++_replies.serial;
        _replies.pending = wait;
        _replies.response = nil;
    }
    NSData *data = [NSJSONSerialization dataWithJSONObject:
        @{@"jsonrpc":@"2.0", @"id":@(serial), @"method":method, @"params":params}
        options:0 error:nil];
    BOOL received = data && concord_send(_session, data.bytes, data.length) &&
        !dispatch_semaphore_wait(wait, dispatch_time(DISPATCH_TIME_NOW, 12 * NSEC_PER_SEC));
    @synchronized (_replies) {
        NSDictionary *response = _replies.response;
        _replies.pending = nil;
        _replies.response = nil;
        if (!received || response[@"error"] || !response[@"result"]) return nil;
        return response;
    }
}

- (BOOL)applyProfile {
    NSData *data = [NSData dataWithContentsOfFile:[_home stringByAppendingPathComponent:@"session.json"]];
    NSDictionary *info = data ? [NSJSONSerialization JSONObjectWithData:data options:0 error:nil] : nil;
    if (![info isKindOfClass:NSDictionary.class] ||
        ![@[@"a.yaml", @"b.yaml"] containsObject:info[@"file"]] ||
        ![info[@"port"] isKindOfClass:NSNumber.class] ||
        ![info[@"secret"] isKindOfClass:NSString.class] || [info[@"secret"] length] != 64 ||
        ![info[@"selection"] isKindOfClass:NSDictionary.class]) return NO;
    int port = [info[@"port"] intValue];
    if (port < 1 || port > 65535) return NO;
    NSDictionary *host = @{
        @"externalController":[NSString stringWithFormat:@"127.0.0.1:%d", port],
        @"secret":info[@"secret"],
        @"externalControllerCors":@{@"allowOrigins":@[], @"allowPrivateNetwork":@NO}
    };
    NSDictionary *whole = @{@"path":[_home stringByAppendingPathComponent:info[@"file"]],
                             @"selection":info[@"selection"], @"host":host};
    return [self call:@"config.apply" params:@{@"source":@{@"whole":whole}}] != nil;
}

- (NSError *)prepareCore {
    NSString *bundle = NSBundle.mainBundle.bundleIdentifier;
    NSString *suffix = @".PacketTunnel";
    if (![bundle hasSuffix:suffix]) return failure(@"Invalid extension identifier");
    NSString *group = [@"group." stringByAppendingString:
        [bundle substringToIndex:bundle.length - suffix.length]];
    NSURL *root = [NSFileManager.defaultManager containerURLForSecurityApplicationGroupIdentifier:group];
    _home = [root.path stringByAppendingPathComponent:@"Rclash"];
    if (!_home) return failure(@"App Group unavailable");
    if (concord_start(NULL) != 0) return failure(@"Concord start");
    _replies = [Replies new];
    _session = concord_open_callback(deliver, (__bridge_retained void *)_replies, releaseReplies);
    if (!_session) return failure(@"Concord session");
    NSDictionary *hello = [self call:@"core.hello" params:@{
        @"protocol":@{@"min":@1,@"max":@1},
        @"client":@{@"name":@"Rclash",@"version":[NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleShortVersionString"]}
    }];
    if (![hello[@"result"][@"protocol"] isEqual:@1] ||
        ![self call:@"core.init" params:@{@"home":_home}]) return failure(@"Concord initialization");
    if (![self call:@"network.update" params:@{@"dnsServers":networkDNS()}]) return failure(@"DNS");
    if (![self applyProfile]) return failure(@"Concord configuration");
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_DGRAM, 0, pair) != 0) return failure(@"Packet socket");
    int fd = pair[0];
    if (fcntl(fd, F_SETFL, O_NONBLOCK) < 0) {
        close(fd); close(pair[1]); return failure(@"Packet socket flags");
    }
    // Concord takes ownership of pair[1], even when adoption fails.
    uint64_t handle = concord_adopt_fd(pair[1]);
    if (!handle || ![self call:@"tun.start" params:@{
            @"source":@{@"kind":@"inherited",@"handle":@(handle)}, @"mtu":@1500,
            @"address":@[@"172.19.0.1/30"], @"dns":@[@"0.0.0.0"]}]) {
        close(fd); return failure(@"Concord TUN");
    }
    _tunnel = YES;
    [self attachSocket:fd];
    return nil;
}

// tun-rs on Darwin uses datagrams prefixed by a big-endian address family.
// The system endpoint is exclusively NEPacketTunnelFlow, with no private APIs.
- (void)readFlow:(int)fd generation:(NSUInteger)generation {
    __weak PacketTunnel *weakSelf = self;
    [self.packetFlow readPacketsWithCompletionHandler:^(NSArray<NSData *> *packets, NSArray<NSNumber *> *families) {
        PacketTunnel *owner = weakSelf;
        if (!owner) return;
        dispatch_async(owner->_packets, ^{
            if (generation != owner->_generation) return;
            for (NSUInteger i = 0; i < packets.count; ++i) {
                if (families[i].intValue != AF_INET) continue;
                uint32_t header = htonl(AF_INET);
                NSData *packet = packets[i];
                struct iovec vec[] = {{&header, sizeof(header)}, {(void *)packet.bytes, packet.length}};
                struct msghdr msg = {.msg_iov = vec, .msg_iovlen = 2};
                if (sendmsg(fd, &msg, 0) < 0 && errno != EAGAIN && errno != ENOBUFS && errno != EINTR) {
                    [owner cancelTunnelWithError:failure(@"Concord packet input")];
                    return;
                }
            }
            [owner readFlow:fd generation:generation];
        });
    }];
}

- (void)attachSocket:(int)fd {
    _reader = dispatch_source_create(DISPATCH_SOURCE_TYPE_READ, fd, 0, _packets);
    __weak PacketTunnel *weakSelf = self;
    dispatch_source_set_event_handler(_reader, ^{
        @autoreleasepool {
            PacketTunnel *owner = weakSelf;
            if (!owner) return;
            NSMutableArray *packets = [NSMutableArray array];
            NSMutableArray *families = [NSMutableArray array];
            for (int i = 0; i < 64; i++) {
                uint8_t buffer[2048];
                ssize_t n = recv(fd, buffer, sizeof(buffer), 0);
                if (n < 0 && (errno == EAGAIN || errno == EINTR)) break;
                if (n <= 0) { [owner cancelTunnelWithError:failure(@"Concord packet output")]; return; }
                uint32_t header;
                if (n <= sizeof(header)) continue;
                memcpy(&header, buffer, sizeof(header));
                if (ntohl(header) != AF_INET) continue;
                [packets addObject:[NSData dataWithBytes:buffer + 4 length:n - 4]];
                [families addObject:@(AF_INET)];
            }
            if (packets.count) [owner.packetFlow writePackets:packets withProtocols:families];
        }
    });
    dispatch_source_set_cancel_handler(_reader, ^{ close(fd); });
    dispatch_resume(_reader);
}

- (void)watchNetwork {
    _monitor = nw_path_monitor_create();
    nw_path_monitor_set_queue(_monitor, _control);
    __block nw_path_t previous;
    __weak PacketTunnel *weakSelf = self;
    nw_path_monitor_set_update_handler(_monitor, ^(nw_path_t path) {
        PacketTunnel *owner = weakSelf;
        if (!owner || !owner->_tunnel) return;
        BOOL changed = previous && !nw_path_is_equal(previous, path);
        previous = path;
        if (!changed || nw_path_get_status(path) != nw_path_status_satisfied) return;
        // Once the VPN owns DNS, resolv may only report the virtual resolver.
        // In that case keep the last physical servers instead of feeding it back.
        NSArray *dns = networkDNS();
        NSMutableDictionary *params = [@{@"interfaceChanged":@YES} mutableCopy];
        if (dns.count) params[@"dnsServers"] = dns;
        [owner call:@"network.update" params:params];
    });
    nw_path_monitor_start(_monitor);
}

- (void)shutdownCore {
    if (_monitor) { nw_path_monitor_cancel(_monitor); _monitor = nil; }
    if (_reader) {
        dispatch_sync(_packets, ^{ self->_generation++; });
        dispatch_source_cancel(_reader);
        _reader = nil;
    }
    if (_pressure) { dispatch_source_cancel(_pressure); _pressure = nil; }
    if (_session) {
        if (_tunnel) [self call:@"tun.stop" params:@{}];
        [self call:@"config.patch" params:@{@"externalController":@"",@"secret":@""}];
        concord_close(_session);
        _session = 0;
        _replies = nil;
    }
    _tunnel = NO;
}

- (void)startTunnelWithOptions:(NSDictionary *)options completionHandler:(void (^)(NSError *))completion {
    dispatch_async(_control, ^{
        NSError *error = [self prepareCore];
        if (error) { [self shutdownCore]; completion(error); return; }
        NEPacketTunnelNetworkSettings *network = [[NEPacketTunnelNetworkSettings alloc]
            initWithTunnelRemoteAddress:@"172.19.0.2"];
        NEIPv4Settings *ipv4 = [[NEIPv4Settings alloc] initWithAddresses:@[@"172.19.0.1"]
                                                           subnetMasks:@[@"255.255.255.252"]];
        ipv4.includedRoutes = @[[NEIPv4Route defaultRoute]];
        network.IPv4Settings = ipv4;
        network.MTU = @1500;
        NEDNSSettings *dns = [[NEDNSSettings alloc] initWithServers:@[@"172.19.0.2"]];
        dns.matchDomains = @[@""];
        network.DNSSettings = dns;
        dispatch_source_t reader = self->_reader;
        [self setTunnelNetworkSettings:network completionHandler:^(NSError *settingsError) {
            dispatch_async(self->_control, ^{
                if (self->_reader != reader) { completion(failure(@"VPN stopped")); return; }
                if (settingsError) { [self shutdownCore]; completion(settingsError); return; }
                [self watchNetwork];
                self->_pressure = dispatch_source_create(DISPATCH_SOURCE_TYPE_MEMORYPRESSURE,
                    0, DISPATCH_MEMORYPRESSURE_NORMAL | DISPATCH_MEMORYPRESSURE_WARN | DISPATCH_MEMORYPRESSURE_CRITICAL, self->_control);
                __weak PacketTunnel *weakSelf = self;
                dispatch_source_set_event_handler(self->_pressure, ^{
                    PacketTunnel *owner = weakSelf;
                    if (!owner || !owner->_pressure) return;
                    unsigned long level = dispatch_source_get_data(owner->_pressure);
                    concord_memory_pressure((level & DISPATCH_MEMORYPRESSURE_CRITICAL) ? 3 :
                                             (level & DISPATCH_MEMORYPRESSURE_WARN) ? 2 : 0);
                });
                dispatch_resume(self->_pressure);
                dispatch_sync(self->_packets, ^{
                    [self readFlow:(int)dispatch_source_get_handle(reader) generation:++self->_generation];
                });
                completion(nil);
            });
        }];
    });
}

- (void)handleAppMessage:(NSData *)message completionHandler:(void (^)(NSData *))completion {
    dispatch_async(_control, ^{
        BOOL ok = self->_tunnel && [message isEqualToData:[@"reload" dataUsingEncoding:NSUTF8StringEncoding]]
            && [self applyProfile];
        if (completion) completion([(ok ? @"ok" : @"failed") dataUsingEncoding:NSUTF8StringEncoding]);
    });
}

- (void)stopTunnelWithReason:(NEProviderStopReason)reason completionHandler:(void (^)(void))completion {
    dispatch_async(_control, ^{ [self shutdownCore]; completion(); });
}
@end
