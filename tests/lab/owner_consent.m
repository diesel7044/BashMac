// Optional lab build only: ask macOS, never handle a password, and require a scoped reason.
// No URL, arbitrary executable, callback origin or configuration provided by the caller.
#import <Foundation/Foundation.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <dispatch/dispatch.h>
int bm_confirm_owner(const char *reason) {
    if (reason == NULL) return 0;
    @autoreleasepool {
        NSString *prompt = [NSString stringWithUTF8String:reason];
        if (prompt.length == 0 || prompt.length > 2048) return 0;
        LAContext *context = [[LAContext alloc] init];
        context.touchIDAuthenticationAllowableReuseDuration = 0;
        NSError *error = nil;
        if (![context canEvaluatePolicy:LAPolicyDeviceOwnerAuthentication error:&error]) return 0;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block BOOL ok = NO;
        [context evaluatePolicy:LAPolicyDeviceOwnerAuthentication localizedReason:prompt
                          reply:^(BOOL accepted, NSError *why) {
                              (void)why;
                              ok = accepted;
                              dispatch_semaphore_signal(done);
                          }];
        const long wait = dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 90 * NSEC_PER_SEC));
        [context invalidate];
        return wait == 0 && ok ? 1 : 0;
    }
}
