#import <AppKit/AppKit.h>
#include <stdio.h>

@interface DemoDelegate : NSObject <NSApplicationDelegate>
@end
@implementation DemoDelegate
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc != 2) return 2;
        NSApplication *app = [NSApplication sharedApplication];
        NSURL *url = [NSURL fileURLWithPath:@(argv[1])];
        NSData *data = [NSData dataWithContentsOfURL:url];
        NSNib *nib = data ? [[NSNib alloc] initWithNibData:data bundle:nil] : nil;
        NSArray *objects = nil;
        if (!nib || ![nib instantiateWithOwner:app topLevelObjects:&objects]) return 3;
        if (![app.delegate isKindOfClass:DemoDelegate.class]) return 4;
        NSMenu *main = app.mainMenu;
        if (main == nil || main.numberOfItems != 1) return 5;
        NSMenu *menu = [main itemAtIndex:0].submenu;
        if (menu == nil || menu.numberOfItems != 3) return 6;
        NSMenuItem *hide = [menu itemAtIndex:0];
        NSMenuItem *separator = [menu itemAtIndex:1];
        NSMenuItem *quit = [menu itemAtIndex:2];
        if (!separator.isSeparatorItem || hide.target != nil || quit.target != app) return 7;
        if (hide.action != @selector(hideOtherApplications:) || quit.action != @selector(terminate:)) return 8;
        printf("%s|%s|%s|%lu\n", main.title.UTF8String, hide.title.UTF8String, hide.keyEquivalent.UTF8String, (unsigned long) hide.keyEquivalentModifierMask);
        printf("%s|%s|%lu\n", quit.title.UTF8String, quit.keyEquivalent.UTF8String, (unsigned long) quit.keyEquivalentModifierMask);
        return objects.count == 0 ? 9 : 0;
    }
}
