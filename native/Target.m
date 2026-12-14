#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <AVFoundation/AVFoundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <stdlib.h>
#import <string.h>
#import <unistd.h>

// Two-tier macOS insertion & text reading.
// Tier 1: Direct AXSelectedText write on verified native Cocoa controls (zero clipboard touch).
// Tier 2: Clipboard-preserving synthetic Cmd+V for Electron / browser / custom editors when
//         the frontmost app hasn't changed and the focused control isn't a password field.
static AXUIElementRef held = NULL;
static CFRange range;
static NSUInteger fingerprint = 0;
static NSUInteger textLength = 0;
static pid_t pid = 0;
static int captureMode = 0; // 0 = none, 1 = AX direct, 2 = paste fallback

static const CGEventFlags kModMask =
    kCGEventFlagMaskControl | kCGEventFlagMaskAlternate | kCGEventFlagMaskShift | kCGEventFlagMaskCommand;

static id attr(AXUIElementRef el, CFStringRef key) {
    CFTypeRef result = NULL;
    if (!el || AXUIElementCopyAttributeValue(el, key, &result) != kAXErrorSuccess) return nil;
    return CFBridgingRelease(result);
}

static AXUIElementRef focusForPid(pid_t targetPid) {
    if (targetPid > 0) {
        AXUIElementRef app = AXUIElementCreateApplication(targetPid);
        if (app) {
            AXUIElementSetMessagingTimeout(app, 0.35f);
            id element = attr(app, kAXFocusedUIElementAttribute);
            CFRelease(app);
            if (element) {
                AXUIElementRef ref = (AXUIElementRef)CFBridgingRetain(element);
                AXUIElementSetMessagingTimeout(ref, 0.35f);
                return ref;
            }
        }
    }
    AXUIElementRef root = AXUIElementCreateSystemWide();
    if (!root) return NULL;
    AXUIElementSetMessagingTimeout(root, 0.35f);
    id element = attr(root, kAXFocusedUIElementAttribute);
    CFRelease(root);
    if (!element) return NULL;
    AXUIElementRef ref = (AXUIElementRef)CFBridgingRetain(element);
    AXUIElementSetMessagingTimeout(ref, 0.35f);
    return ref;
}

void vi_reset(void) {
    if (held) {
        CFRelease(held);
        held = NULL;
    }
    captureMode = 0;
    pid = 0;
    fingerprint = 0;
    textLength = 0;
}

int vi_permission(int ask) {
    NSDictionary *options = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @(ask != 0)};
    return AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
}

int vi_mic(void) { return (int)[AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]; }

static BOOL selection(AXUIElementRef el, CFRange *r, NSUInteger *hash, NSUInteger *len) {
    id sr = attr(el, kAXSelectedTextRangeAttribute);
    id text = attr(el, kAXValueAttribute);
    if (!sr || CFGetTypeID((__bridge CFTypeRef)sr) != AXValueGetTypeID() || ![text isKindOfClass:NSString.class]) {
        return NO;
    }
    NSString *str = (NSString *)text;
    *hash = [str hash];
    *len = str.length;
    return AXValueGetValue((__bridge AXValueRef)sr, kAXValueCFRangeType, r);
}

static void waitForModifiersRelease(int maxMs) {
    int waited = 0;
    while (waited < maxMs) {
        CGEventFlags flags = CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState);
        if ((flags & kModMask) == 0) break;
        usleep(10 * 1000);
        waited += 10;
    }
}

static void postCommandKey(CGKeyCode keycode) {
    CGEventSourceRef src = CGEventSourceCreate(kCGEventSourceStateHIDSystemState);
    for (int i = 0; i < 2; i++) {
        CGEventRef ev = CGEventCreateKeyboardEvent(src, keycode, i == 0);
        if (ev) {
            CGEventSetFlags(ev, kCGEventFlagMaskCommand);
            CGEventPost(kCGHIDEventTap, ev);
            CFRelease(ev);
        }
    }
    if (src) CFRelease(src);
}

static NSArray<NSDictionary<NSPasteboardType, NSData *> *> *snapshotPasteboard(NSPasteboard *pb) {
    NSMutableArray *saved = [NSMutableArray array];
    for (NSPasteboardItem *item in pb.pasteboardItems) {
        NSMutableDictionary *dict = [NSMutableDictionary dictionary];
        for (NSPasteboardType type in item.types) {
            NSData *data = [item dataForType:type];
            if (data) dict[type] = [data copy];
        }
        if (dict.count > 0) [saved addObject:dict];
    }
    return saved;
}

static void restorePasteboard(NSPasteboard *pb, NSArray<NSDictionary<NSPasteboardType, NSData *> *> *saved) {
    [pb clearContents];
    if (saved.count == 0) return;
    NSMutableArray<NSPasteboardItem *> *items = [NSMutableArray arrayWithCapacity:saved.count];
    for (NSDictionary<NSPasteboardType, NSData *> *dict in saved) {
        NSPasteboardItem *item = [[NSPasteboardItem alloc] init];
        for (NSPasteboardType type in dict) {
            [item setData:dict[type] forType:type];
        }
        [items addObject:item];
    }
    [pb writeObjects:items];
}

static int pasteWithRestore(NSString *text) {
    waitForModifiersRelease(250);
    NSPasteboard *pb = NSPasteboard.generalPasteboard;
    NSArray<NSDictionary<NSPasteboardType, NSData *> *> *saved = snapshotPasteboard(pb);
    [pb clearContents];
    NSPasteboardItem *transient = [[NSPasteboardItem alloc] init];
    [transient setString:text forType:NSPasteboardTypeString];
    [transient setData:[NSData data] forType:@"org.nspasteboard.TransientType"];
    if (![pb writeObjects:@[ transient ]]) {
        restorePasteboard(pb, saved);
        return 0;
    }
    NSInteger change = pb.changeCount;
    postCommandKey(9); // 'v'
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(600 * NSEC_PER_MSEC)), dispatch_get_main_queue(), ^{
        if (pb.changeCount == change) {
            restorePasteboard(pb, saved);
        }
    });
    return 1;
}

int vi_capture(void) {
    vi_reset();
    if (!AXIsProcessTrusted()) return 0;
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!app) return 0;
    pid_t frontPid = app.processIdentifier;
    NSString *bundle = app.bundleIdentifier.lowercaseString ?: @"";
    if (frontPid == getpid() || [bundle containsString:@"terminal"] || [bundle containsString:@"iterm"] ||
        [bundle containsString:@"ghostty"] || [bundle containsString:@"warp"]) {
        return 0;
    }
    AXUIElementRef el = focusForPid(frontPid);
    if (el && [attr(el, kAXSubroleAttribute) isEqual:@"AXSecureTextField"]) {
        CFRelease(el);
        return -1;
    }
    pid = frontPid;
    if (el && selection(el, &range, &fingerprint, &textLength)) {
        Boolean writable = false;
        if (AXUIElementIsAttributeSettable(el, kAXSelectedTextAttribute, &writable) == kAXErrorSuccess && writable) {
            held = el;
            captureMode = 1;
            return 1;
        }
    }
    if (el) CFRelease(el);
    // Tier 2 fallback: Electron, browsers, and custom editors that don't expose writable AXSelectedText.
    captureMode = 2;
    return 1;
}

int vi_write(const char *utf8) {
    if (captureMode == 0 || !utf8 || !AXIsProcessTrusted()) return 0;
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!app || pid != app.processIdentifier) return 0;
    NSString *s = [NSString stringWithUTF8String:utf8];
    if (!s) return 0;

    if (captureMode == 1 && held) {
        AXUIElementRef current = focusForPid(pid);
        BOOL same = current && CFEqual(held, current);
        if (current) CFRelease(current);
        CFRange now;
        NSUInteger hash = 0;
        NSUInteger len = 0;
        if (!same || !selection(held, &now, &hash, &len) || hash != fingerprint || len != textLength ||
            now.location != range.location || now.length != range.length) {
            return 0;
        }
        if (AXUIElementSetAttributeValue(held, kAXSelectedTextAttribute, (__bridge CFStringRef)s) == kAXErrorSuccess) {
            return 1;
        }
        // Control claimed settable but rejected the write: fall back to clipboard-preserving paste.
        return pasteWithRestore(s);
    }

    // Tier 2: verify we did not land in a password field before pasting.
    AXUIElementRef current = focusForPid(pid);
    if (current) {
        BOOL secure = [attr(current, kAXSubroleAttribute) isEqual:@"AXSecureTextField"];
        CFRelease(current);
        if (secure) return 0;
    }
    return pasteWithRestore(s);
}

// Read the user's edited selection or text box in the frontmost app for dictionary learning.
// Caller must free the returned UTF-8 string via vi_free_string().
char *vi_grab_text(void) {
    if (!AXIsProcessTrusted()) return NULL;
    NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
    if (!app || app.processIdentifier == getpid()) return NULL;
    AXUIElementRef el = focusForPid(app.processIdentifier);
    if (el) {
        if ([attr(el, kAXSubroleAttribute) isEqual:@"AXSecureTextField"]) {
            CFRelease(el);
            return NULL;
        }
        id sel = attr(el, kAXSelectedTextAttribute);
        if ([sel isKindOfClass:NSString.class]) {
            NSString *trimmed = [(NSString *)sel stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
            if (trimmed.length > 0) {
                CFRelease(el);
                return strdup([(NSString *)sel UTF8String]);
            }
        }
        id val = attr(el, kAXValueAttribute);
        if ([val isKindOfClass:NSString.class]) {
            NSString *trimmed = [(NSString *)val stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
            if (trimmed.length > 0) {
                CFRelease(el);
                return strdup([(NSString *)val UTF8String]);
            }
        }
        CFRelease(el);
    }
    // Fallback for Electron / browsers: copy current selection via synthetic Cmd+C, then restore pasteboard.
    waitForModifiersRelease(500);
    NSPasteboard *pb = NSPasteboard.generalPasteboard;
    NSArray<NSDictionary<NSPasteboardType, NSData *> *> *saved = snapshotPasteboard(pb);
    NSInteger before = pb.changeCount;
    postCommandKey(8); // 'c'
    int waited = 0;
    while (pb.changeCount == before && waited < 350) {
        usleep(15 * 1000);
        waited += 15;
    }
    if (pb.changeCount == before) return NULL;
    NSString *got = [pb stringForType:NSPasteboardTypeString];
    restorePasteboard(pb, saved);
    if (!got) return NULL;
    NSString *trimmed = [got stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    return trimmed.length > 0 ? strdup(got.UTF8String) : NULL;
}

void vi_free_string(char *p) { free(p); }

// Called only from the dedicated capture thread, never from the AppKit loop.
int vi_request_mic(void) {
    if (vi_mic() == AVAuthorizationStatusNotDetermined) {
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                 completionHandler:^(BOOL __unused granted) {
                                     dispatch_semaphore_signal(done);
                                 }];
        dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 60 * NSEC_PER_SEC));
    }
    return vi_mic() == AVAuthorizationStatusAuthorized;
}
