#import <AppKit/AppKit.h>
#import <objc/runtime.h>

static void report(NSString *message) {
    fprintf(stderr, "%s\n", message.UTF8String);
    fflush(stderr);
}

@interface FixtureDrag : NSObject
@property (nonatomic, strong) NSPasteboard *draggingPasteboard;
@end
@implementation FixtureDrag
@end

static NSView *findDropView(NSView *view) {
    if ([view isKindOfClass:NSClassFromString(@"TrayLinkStatusFileDropView")]) {
        return view;
    }
    for (NSView *child in view.subviews) {
        NSView *match = findDropView(child);
        if (match) {
            return match;
        }
    }
    return nil;
}

static NSView *statusDropView(void) {
    for (NSWindow *window in NSApp.windows) {
        NSView *view = findDropView(window.contentView);
        if (view) {
            return view;
        }
    }
    return nil;
}

static void (*trayMouseDown)(id, SEL, NSEvent *);
static void (*trayMouseUp)(id, SEL, NSEvent *);

static void observeMouseDown(id target, SEL selector, NSEvent *event) {
    report(@"TRAY_MOUSE_DOWN");
    trayMouseDown(target, selector, event);
}

static void observeMouseUp(id target, SEL selector, NSEvent *event) {
    report(@"TRAY_MOUSE_UP");
    trayMouseUp(target, selector, event);
}

static void clickThroughDropView(NSView *view) {
    Class pointerClass = view.superview.class;
    Method down = class_getInstanceMethod(pointerClass, @selector(mouseDown:));
    Method up = class_getInstanceMethod(pointerClass, @selector(mouseUp:));
    trayMouseDown = (void *)method_setImplementation(down, (IMP)observeMouseDown);
    trayMouseUp = (void *)method_setImplementation(up, (IMP)observeMouseUp);

    NSRect bounds = view.bounds;
    NSPoint center = [view convertPoint:NSMakePoint(NSMidX(bounds), NSMidY(bounds)) toView:nil];
    for (NSNumber *code in @[@(NSEventTypeLeftMouseDown), @(NSEventTypeLeftMouseUp)]) {
        NSEventType type = code.unsignedIntegerValue;
        NSEvent *event = [NSEvent mouseEventWithType:type
            location:center modifierFlags:0 timestamp:0 windowNumber:view.window.windowNumber
            context:nil eventNumber:1 clickCount:1 pressure:type == NSEventTypeLeftMouseDown ? 1 : 0];
        if (type == NSEventTypeLeftMouseDown) {
            [view mouseDown:event];
        } else {
            [view mouseUp:event];
        }
    }
    method_setImplementation(down, (IMP)trayMouseDown);
    method_setImplementation(up, (IMP)trayMouseUp);
}

__attribute__((constructor))
static void observe_app(void) {
    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    [center addObserverForName:NSPopoverDidShowNotification object:nil queue:nil usingBlock:^(NSNotification *note) {
        report(@"POPOVER_SHOWN");
        if ([NSProcessInfo.processInfo.environment[@"TRAY_LINK_QA_AUTO_CLOSE"] boolValue]) {
            dispatch_async(dispatch_get_main_queue(), ^{
                [(NSPopover *)note.object close];
            });
        }
    }];
    [center addObserverForName:NSPopoverDidCloseNotification object:nil queue:nil usingBlock:^(NSNotification *note) {
        report(@"POPOVER_CLOSED");
    }];
    [center addObserverForName:@"TrayLink_OnOpenFile" object:nil queue:nil usingBlock:^(NSNotification *note) {
        NSString *path = [note.object precomposedStringWithCanonicalMapping];
        report([@"OPEN_FILE " stringByAppendingString:path]);
    }];
    [center addObserverForName:NSApplicationDidFinishLaunchingNotification object:nil queue:nil usingBlock:^(NSNotification *note) {
        dispatch_async(dispatch_get_main_queue(), ^{
            NSView *view = statusDropView();
            if ([view.registeredDraggedTypes containsObject:NSPasteboardTypeFileURL]) {
                report([NSString stringWithFormat:@"DROP_VIEW_READY responder=%@ size=%@", view.nextResponder.className, NSStringFromSize(view.bounds.size)]);
            } else {
                report(@"DROP_VIEW_UNAVAILABLE");
            }
            report(@"APP_READY");
            NSDictionary<NSString *, NSString *> *environment = NSProcessInfo.processInfo.environment;
            if (view && [environment[@"TRAY_LINK_QA_CLICK"] boolValue]) {
                clickThroughDropView(view);
            }
            NSString *dropPath = environment[@"TRAY_LINK_QA_DROP_FILE"];
            if (!dropPath.length || !view) {
                return;
            }
            FixtureDrag *drag = [FixtureDrag new];
            drag.draggingPasteboard = [NSPasteboard pasteboardWithUniqueName];
            NSArray *valid = @[[NSURL fileURLWithPath:dropPath]];
            [drag.draggingPasteboard writeObjects:valid];
            id<NSDraggingDestination> target = (id<NSDraggingDestination>)view;
            report([NSString stringWithFormat:@"DRAG_SUPPORTED %d %d %d",
                [target draggingEntered:(id<NSDraggingInfo>)drag] == NSDragOperationCopy,
                [target prepareForDragOperation:(id<NSDraggingInfo>)drag],
                [target performDragOperation:(id<NSDraggingInfo>)drag]]);
            [drag.draggingPasteboard clearContents];
            [drag.draggingPasteboard writeObjects:[valid arrayByAddingObject:[NSURL fileURLWithPath:@"/tmp/invalid.txt"]]];
            report([NSString stringWithFormat:@"DRAG_MIXED_REJECTED %d %d %d",
                [target draggingEntered:(id<NSDraggingInfo>)drag] == NSDragOperationNone,
                ![target prepareForDragOperation:(id<NSDraggingInfo>)drag],
                ![target performDragOperation:(id<NSDraggingInfo>)drag]]);
        });
    }];
}
