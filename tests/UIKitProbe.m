#include <stdio.h>
#include <stdlib.h>
#import <UIKit/UIKit.h>

static void reportException(NSException *exception) {
    fprintf(stderr, "UIKit exception: %s\n", exception.description.UTF8String);
    fflush(stderr);
}

@interface ProbeScene : UIResponder <UIWindowSceneDelegate>
@property(nonatomic,strong) UIWindow *window;
@end
@implementation ProbeScene
- (void)sceneDidBecomeActive:(UIScene *)scene {
    @autoreleasepool {
        NSString *result = [NSHomeDirectory() stringByAppendingPathComponent:@"Documents/probe.txt"];
        [@"started" writeToFile:result atomically:YES encoding:NSUTF8StringEncoding error:nil];
        NSBundle *bundle = NSBundle.mainBundle;
        UIView *panel = [bundle loadNibNamed:@"Panel" owner:nil options:nil].firstObject;
        UIView *adaptive = [bundle loadNibNamed:@"Adaptive" owner:nil options:nil].firstObject;
        UIViewController *controller = [[UIStoryboard storyboardWithName:@"Launch" bundle:bundle]
                                        instantiateInitialViewController];
        if (![panel isKindOfClass:UIView.class] || ![controller.view isKindOfClass:UIView.class]
            || adaptive.subviews.count != 2 || ![adaptive.subviews.firstObject isKindOfClass:UILabel.class]
            || ![adaptive.subviews.lastObject isKindOfClass:UIImageView.class]) {
            exit(1);
        }
        UILabel *title = (UILabel *)adaptive.subviews.firstObject;
        if (![title.text isEqualToString:@"Demo"]) exit(1);
        [adaptive layoutIfNeeded];
        NSString *line = [NSString stringWithFormat:@"UIKIT_RESULT %.1f %.1f %ld %ld %.2f %d %d %ld",
               panel.bounds.size.width, panel.bounds.size.height,
               (long)title.numberOfLines, (long)title.textAlignment, title.alpha,
               title.clipsToBounds, title.userInteractionEnabled, (long)title.contentMode];
        [line writeToFile:result atomically:YES encoding:NSUTF8StringEncoding error:nil];
        puts(line.UTF8String);
        fflush(stdout);
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            exit(0);
        });
    }
}
@end

@interface Probe : UIResponder <UIApplicationDelegate>
@end

@implementation Probe
@end

int main(int argc, char **argv) {
    @autoreleasepool {
        NSSetUncaughtExceptionHandler(&reportException);
        return UIApplicationMain(argc, argv, nil, NSStringFromClass(Probe.class));
    }
}
