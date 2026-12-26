#import <AVFoundation/AVFoundation.h>
#import <UIKit/UIKit.h>

typedef void (*ScanResult)(int64_t, const uint8_t *, size_t, bool);

@interface RclashScanner : UIViewController <AVCaptureMetadataOutputObjectsDelegate>
@property(nonatomic) int64_t request;
@property(nonatomic) ScanResult result;
@property(nonatomic, strong) AVCaptureVideoPreviewLayer *preview;
@property(nonatomic, strong) dispatch_queue_t cameraQueue;
- (void)finish:(NSString *)value failed:(bool)failed;
@end

@implementation RclashScanner
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.blackColor;
    self.navigationItem.title = [NSLocale.preferredLanguages.firstObject hasPrefix:@"zh"]
        ? @"扫码后自动添加订阅" : @"Scan to add subscription";
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemCancel target:self action:@selector(cancel)];
    [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(background:)
        name:UIApplicationDidEnterBackgroundNotification object:nil];
}

- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    if (self.preview || !self.result) return;
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeVideo completionHandler:^(BOOL granted) {
        dispatch_async(dispatch_get_main_queue(), ^{
            if (!self.result) return;
            if (granted) [self startPreview];
            else [self finish:nil failed:true];
        });
    }];
}

- (void)startPreview {
    AVCaptureDevice *camera = [AVCaptureDevice defaultDeviceWithMediaType:AVMediaTypeVideo];
    AVCaptureDeviceInput *input = camera ? [AVCaptureDeviceInput deviceInputWithDevice:camera error:NULL] : nil;
    AVCaptureSession *session = [AVCaptureSession new];
    AVCaptureMetadataOutput *output = [AVCaptureMetadataOutput new];
    if (!input || ![session canAddInput:input]) return [self finish:nil failed:true];
    [session addInput:input];
    if (![session canAddOutput:output]) return [self finish:nil failed:true];
    [session addOutput:output];
    if (![output.availableMetadataObjectTypes containsObject:AVMetadataObjectTypeQRCode]) {
        return [self finish:nil failed:true];
    }
    if ([session canSetSessionPreset:AVCaptureSessionPreset1280x720]) {
        session.sessionPreset = AVCaptureSessionPreset1280x720;
    }
    output.metadataObjectTypes = @[AVMetadataObjectTypeQRCode];
    [output setMetadataObjectsDelegate:self queue:dispatch_get_main_queue()];
    self.preview = [AVCaptureVideoPreviewLayer layerWithSession:session];
    self.preview.videoGravity = AVLayerVideoGravityResizeAspectFill;
    [self.view.layer addSublayer:self.preview];
    [self.view setNeedsLayout];
    self.cameraQueue = dispatch_queue_create("com.rclash.camera", DISPATCH_QUEUE_SERIAL);
    dispatch_async(self.cameraQueue, ^{
        [session startRunning];
        if (!session.isRunning) {
            dispatch_async(dispatch_get_main_queue(), ^{ [self finish:nil failed:true]; });
        }
    });
}

- (void)viewDidLayoutSubviews {
    [super viewDidLayoutSubviews];
    self.preview.frame = self.view.bounds;
    UIInterfaceOrientation orientation = self.view.window.windowScene.interfaceOrientation;
    if (orientation != UIInterfaceOrientationUnknown && self.preview.connection.isVideoOrientationSupported) {
        self.preview.connection.videoOrientation = (AVCaptureVideoOrientation)orientation;
    }
}

- (void)captureOutput:(AVCaptureOutput *)output didOutputMetadataObjects:(NSArray<AVMetadataObject *> *)objects
       fromConnection:(AVCaptureConnection *)connection {
    AVMetadataMachineReadableCodeObject *code = (AVMetadataMachineReadableCodeObject *)objects.firstObject;
    if (code) [self finish:code.stringValue ?: @"" failed:false];
}

- (void)background:(NSNotification *)notification { [self cancel]; }
- (void)cancel { [self finish:nil failed:false]; }

- (void)finish:(NSString *)value failed:(bool)failed {
    ScanResult result = self.result;
    if (!result) return;
    self.result = NULL;
    AVCaptureSession *session = self.preview.session;
    if (session) dispatch_async(self.cameraQueue, ^{ [session stopRunning]; });
    [self dismissViewControllerAnimated:YES completion:nil];
    result(self.request, (const uint8_t *)value.UTF8String, [value lengthOfBytesUsingEncoding:NSUTF8StringEncoding], failed);
}
@end

void rclash_scan_qr(int64_t request, ScanResult result) {
    dispatch_async(dispatch_get_main_queue(), ^{
        if (![NSBundle.mainBundle objectForInfoDictionaryKey:@"NSCameraUsageDescription"]) {
            return result(request, NULL, 0, true);
        }
        UIViewController *root = nil;
        for (UIScene *scene in UIApplication.sharedApplication.connectedScenes) {
            if (scene.activationState == UISceneActivationStateForegroundActive &&
                [scene isKindOfClass:UIWindowScene.class]) {
                root = ((UIWindowScene *)scene).keyWindow.rootViewController;
                if (root) break;
            }
        }
        if (!root.view.window || root.presentedViewController) {
            return result(request, NULL, 0, true);
        }
        RclashScanner *scanner = [RclashScanner new];
        scanner.request = request;
        scanner.result = result;
        UINavigationController *navigation = [[UINavigationController alloc] initWithRootViewController:scanner];
        navigation.modalPresentationStyle = UIModalPresentationFullScreen;
        [root presentViewController:navigation animated:YES completion:nil];
    });
}
