#import <AppKit/AppKit.h>
#include <stdio.h>

@interface WindowProbeOwner : NSWindowController
@property(nonatomic, strong) NSButton *button;
@property(nonatomic, strong) NSTextField *label;
@property(nonatomic, strong) NSTextField *entry;
@property(nonatomic, copy) NSString *value;
@property(nonatomic) BOOL confirmed;
@end

@implementation WindowProbeOwner
- (void)confirm:(id)sender {
    if (sender == self.button) {
        self.confirmed = YES;
        self.label.stringValue = @"Confirmed";
    }
}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        if (argc != 2) return 2;
        [NSApplication sharedApplication];
        WindowProbeOwner *owner = [[WindowProbeOwner alloc] initWithWindow:nil];
        owner.value = @"Initial text";
        NSData *data = [NSData dataWithContentsOfFile:@(argv[1])];
        NSNib *nib = data ? [[NSNib alloc] initWithNibData:data bundle:nil] : nil;
        NSArray *objects = nil;
        if (!nib || ![nib instantiateWithOwner:owner topLevelObjects:&objects]) return 3;
        NSWindow *window = owner.window;
        if (!window || ![window.title isEqualToString:@"AppKit window fixture"]) return 4;
        if (owner.button.superview != window.contentView ||
            owner.label.superview != window.contentView ||
            owner.entry.superview != window.contentView) return 5;
        if (![owner.button.title isEqualToString:@"Confirm"] ||
            ![owner.button.keyEquivalent isEqualToString:@"\r"] ||
            owner.button.target != owner || owner.button.action != @selector(confirm:)) return 6;
        if (![owner.label.stringValue isEqualToString:@"Value"] ||
            !owner.entry.editable || !owner.entry.selectable ||
            ![owner.entry.stringValue isEqualToString:@"Initial text"]) return 7;
        BOOL width = NO;
        for (NSLayoutConstraint *constraint in owner.button.constraints) {
            if (constraint.firstItem == owner.button &&
                constraint.firstAttribute == NSLayoutAttributeWidth &&
                constraint.constant == 86 && constraint.secondItem == nil) {
                width = YES;
            }
        }
        BOOL trailing = NO;
        for (NSLayoutConstraint *constraint in window.contentView.constraints) {
            if (constraint.firstItem == window.contentView &&
                constraint.secondItem == owner.button &&
                constraint.firstAttribute == NSLayoutAttributeTrailing &&
                constraint.relation == NSLayoutRelationGreaterThanOrEqual &&
                constraint.priority == 750) {
                trailing = YES;
            }
        }
        if (!width || !trailing) return 8;
        NSDictionary *binding = [owner.entry infoForBinding:NSValueBinding];
        if (binding[NSObservedObjectKey] != owner ||
            ![binding[NSObservedKeyPathKey] isEqualToString:@"value"]) return 11;
        owner.value = @"Updated";
        if (![owner.entry.stringValue isEqualToString:@"Updated"]) return 12;
        [owner.button performClick:nil];
        if (!owner.confirmed || ![owner.label.stringValue isEqualToString:@"Confirmed"]) return 9;
        printf("window=%s\n", window.title.UTF8String);
        printf("button=%s label=%s entry=%s\n", owner.button.title.UTF8String,
               owner.label.stringValue.UTF8String, owner.entry.stringValue.UTF8String);
        printf("window-style=%lu constraints=OK\n", (unsigned long)window.styleMask);
        return objects.count == 0 ? 10 : 0;
    }
}
