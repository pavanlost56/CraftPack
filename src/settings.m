#import <AppKit/AppKit.h>

// All Cocoa calls and callbacks run on the application's main thread.
extern void cp_event(int action, const char *path);
static NSUserDefaults *prefs(void) { return NSUserDefaults.standardUserDefaults; }
static NSArray *titles(void) {
    return @[@"General", @"Appearance", @"Compression", @"Extraction", @"File Access",
             @"Performance", @"Passwords", @"Finder", @"Support"];
}
@interface CPPage : NSView
@end
@implementation CPPage
- (BOOL)isFlipped { return YES; }
@end

@interface CPSettings : NSObject
@property NSWindow *window;
@property CPPage *page;
@property CGFloat y;
@property NSInteger section;
@property NSArray<NSButton *> *tabs;
@end

static CPSettings *controller;
@implementation CPSettings
- (void)changed:(NSControl *)control {
    NSInteger value = [control isKindOfClass:NSPopUpButton.class] ?
        ((NSPopUpButton *)control).indexOfSelectedItem : control.integerValue;
    [prefs() setInteger:value forKey:control.identifier];
    cp_event(0,NULL);
    if ([control.identifier isEqual:@"Format"] || [control.identifier isEqual:@"Method"]) [self render];
}
- (void)check:(NSString *)title key:(NSString *)key {
    NSButton *button = [NSButton checkboxWithTitle:title target:self action:@selector(changed:)];
    button.identifier = key;
    button.state = [prefs() boolForKey:key];
    button.frame = NSMakeRect(30,_y,700,24);
    [_page addSubview:button];
    _y += 30;
}
- (void)label:(NSString *)text {
    NSTextField *label = [NSTextField labelWithString:text];
    label.font = [NSFont systemFontOfSize:13 weight:NSFontWeightMedium];
    label.frame = NSMakeRect(32,_y+4,690,20);
    [_page addSubview:label];
}
- (void)note:(NSString *)text {
    NSTextField *label = [NSTextField wrappingLabelWithString:text];
    label.font = [NSFont systemFontOfSize:12];
    label.textColor = NSColor.secondaryLabelColor;
    CGFloat h = ceil([label.cell cellSizeForBounds:NSMakeRect(0,0,660,200)].height)+3;
    label.frame = NSMakeRect(34,_y+2,660,h);
    [_page addSubview:label];
    _y += h+10;
}
- (void)rule {
    NSBox *line = [NSBox new];
    line.boxType = NSBoxSeparator;
    line.frame = NSMakeRect(28,_y+8,684,1);
    [_page addSubview:line];
    _y += 24;
}
- (void)choice:(NSString *)label key:(NSString *)key items:(NSArray *)items {
    [self label:label];
    NSPopUpButton *popup = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(250,_y,340,26) pullsDown:NO];
    [popup addItemsWithTitles:items];
    NSInteger index = [prefs() integerForKey:key];
    [popup selectItemAtIndex:MAX(0, MIN(index,(NSInteger)items.count-1))];
    popup.identifier = key;
    popup.target = self;
    popup.action = @selector(changed:);
    [_page addSubview:popup];
    _y += 34;
}
- (void)button:(NSString *)title action:(SEL)action {
    NSButton *button = [NSButton buttonWithTitle:title target:self action:action];
    [button sizeToFit];
    [button setFrameOrigin:NSMakePoint(27,_y)];
    [_page addSubview:button];
    _y += 35;
}
- (void)chooseFolder:(id)sender {
    NSOpenPanel *panel = [NSOpenPanel openPanel];
    panel.title = @"Choose a default output folder";
    panel.prompt = @"Choose Folder";
    panel.canChooseFiles = NO;
    panel.canChooseDirectories = YES;
    panel.canCreateDirectories = YES;
    [panel beginSheetModalForWindow:_window completionHandler:^(NSModalResponse result) {
        if (result == NSModalResponseOK) {
            [prefs() setObject:panel.URL.path forKey:@"OutputFolder"];
            cp_event(0,NULL);
            [self render];
        }
    }];
}
- (void)clearFolder:(id)sender {
    [prefs() removeObjectForKey:@"OutputFolder"];
    [prefs() removeObjectForKey:@"SaveTo"];
    [prefs() removeObjectForKey:@"ExtractTo"];
    cp_event(0,NULL);
    [self render];
}
- (void)forget:(id)sender { cp_event(1,NULL); }
- (void)github:(id)sender { [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:@"https://github.com/pavanlost56/CraftPack"]]; }
- (void)issues:(id)sender { [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:@"https://github.com/pavanlost56/CraftPack/issues"]]; }
- (void)selectTab:(NSButton *)sender { _section = sender.tag; [self render]; }
- (void)render {
    _window.title = titles()[_section];
    for (NSButton *b in _tabs) {
        BOOL active = b.tag == _section;
        b.contentTintColor = active ? NSColor.systemBlueColor : NSColor.secondaryLabelColor;
        b.attributedTitle = [[NSAttributedString alloc] initWithString:titles()[b.tag]
            attributes:@{NSForegroundColorAttributeName:b.contentTintColor,
                         NSFontAttributeName:[NSFont systemFontOfSize:11.5 weight:NSFontWeightMedium]}];
        b.layer.backgroundColor = active ? [NSColor.systemBlueColor colorWithAlphaComponent:0.14].CGColor : NSColor.clearColor.CGColor;
        [b setAccessibilityValue:@(active)];
    }
    [_page removeFromSuperview];
    _page = [[CPPage alloc] initWithFrame:NSMakeRect(0,74,740,500)];
    [_window.contentView addSubview:_page];
    _y = 22;
    NSString *folder = [prefs() stringForKey:@"OutputFolder"];
    NSArray *locations = folder ? @[@"Beside the source", @"Downloads", @"Desktop", @"Custom folder"] : @[@"Beside the source", @"Downloads", @"Desktop"];
    switch (_section) {
        case 0:
            [self choice:@"When dropping files" key:@"Drop" items:@[@"Automatic", @"Open archive", @"Compress"]];
            [self note:@"Automatic opens a single archive for browsing. Drop a folder, ordinary files or multiple items to start a new archive."];
            [self rule];
            [self check:@"Show extraction options when an archive opens" key:@"PromptExtract"];
            [self check:@"Play a sound after successful compression or extraction" key:@"Sound"];
            [self rule];
            [self note:@"Use ⌘O to open an archive, ⌘N to compress and ⌘E to extract. Settings are saved automatically."];
            break;
        case 1:
            [self choice:@"Text size" key:@"Zoom" items:@[@"Standard", @"Large", @"Extra large"]];
            [self choice:@"Archive rows" key:@"Rows" items:@[@"Standard", @"Compact", @"Spacious"]];
            [self rule];
            [self check:@"Show hidden system files in the archive browser" key:@"Hidden"];
            [self check:@"Show the action toolbar" key:@"Toolbar"];
            [self note:@"You can always reopen Settings from the CraftPack menu with ⌘,."];
            break;
        case 2:
            [self choice:@"Default format" key:@"Format" items:@[@"ZIP",@"7Z",@"TAR",@"TAR.GZ",@"TAR.BZ2",@"TAR.XZ",@"TAR.ZST"]];
            if (![prefs() integerForKey:@"Format"])
                [self choice:@"ZIP method" key:@"Method" items:@[@"Store",@"Deflate",@"Bzip2",@"Zstandard"]];
            if ([prefs() integerForKey:@"Format"] != 2 && ([prefs() integerForKey:@"Format"] || [prefs() integerForKey:@"Method"]))
                [self choice:@"Compression level" key:@"Level" items:@[@"Fast",@"Normal",@"Best"]];
            [self choice:@"Save new archives" key:@"SaveTo" items:locations];
            [self rule];
            [self check:@"Use the parent folder name for multiple files" key:@"Parent"];
            [self check:@"Exclude system metadata such as .DS_Store" key:@"Exclude"];
            [self check:@"Verify integrity after compression" key:@"Verify"];
            [self note:@"These defaults apply to new archives. You can change the format and level before compressing."];
            break;
        case 3:
            [self choice:@"Extract files" key:@"ExtractTo" items:locations];
            [self check:@"Create a folder named after the archive" key:@"Subfolder"];
            [self rule];
            [self check:@"Show extracted files in Finder" key:@"RevealExtract"];
            [self note:@"Existing files are skipped by default. Select Overwrite in the extraction dialog for a single operation."];
            break;
        case 4:
            [self label:@"Custom output folder"]; _y += 28;
            [self note:folder ?: @"No custom folder selected."];
            [self button:@"Choose Folder…" action:@selector(chooseFolder:)];
            if (folder) [self button:@"Forget Folder" action:@selector(clearFolder:)];
            [self rule];
            [self note:@"Choose a folder here, then select Custom folder under Compression or Extraction. This saves a location only. macOS controls access to files and external drives."];
            break;
        case 5:
            [self label:@"Extraction limits"]; _y += 34;
            [self choice:@"Maximum file size" key:@"FileLimit" items:@[@"4 GiB",@"2 GiB",@"1 GiB",@"512 MiB"]];
            [self choice:@"Maximum total size" key:@"TotalLimit" items:@[@"16 GiB",@"8 GiB",@"4 GiB"]];
            [self choice:@"Maximum entries" key:@"Entries" items:@[@"100,000",@"50,000",@"10,000"]];
            [self rule];
            [self note:@"Lower limits reduce how much disk space a large archive can consume. CraftPack runs one archive operation at a time."];
            break;
        case 6:
            [self check:@"Require a password when creating 7Z archives" key:@"RequireKey"];
            [self rule];
            [self button:@"Forget Current Password" action:@selector(forget:)];
            [self note:@"Passwords stay in memory for the current archive. CraftPack never writes them to settings. Forgetting clears the current fields without interrupting work in progress."];
            break;
        case 7:
            [self check:@"Reveal newly created archives in Finder" key:@"RevealCreate"];
            [self check:@"Show the destination in Finder after extraction" key:@"RevealExtract"];
            [self rule];
            [self note:@"In Finder, right-click an archive and choose Open With → CraftPack. Install CraftPack in Applications to keep it available. You can also drag files onto the main window."];
            break;
        case 8:
            [self label:[@"CraftPack " stringByAppendingString:[NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleShortVersionString"] ?: @""]]; _y += 32;
            [self note:@"CraftPack is open source. Star the project, suggest improvements or report a problem on GitHub."];
            [self button:@"View CraftPack on GitHub" action:@selector(github:)];
            [self button:@"Report an Issue" action:@selector(issues:)];
            break;
    }
    [self rule];
    NSButton *done = [NSButton buttonWithTitle:@"Done" target:_window action:@selector(performClose:)];
    done.keyEquivalent = @"\r";
    done.frame = NSMakeRect(621,_y,94,30);
    [_page addSubview:done];
    CGFloat height = _y + 118;
    NSRect frame = _window.frame;
    CGFloat delta = height - _window.contentView.bounds.size.height;
    frame.origin.y -= delta;
    frame.size.height += delta;
    [_window setFrame:frame display:YES animate:_window.visible];
}
- (void)show:(id)sender {
    if (!_window) {
        _window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,740,350)
            styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable
            backing:NSBackingStoreBuffered defer:NO];
        _window.releasedWhenClosed = NO;
        _window.contentView = [[CPPage alloc] initWithFrame:NSMakeRect(0,0,740,350)];
        NSArray *icons = @[@"gearshape",@"paintbrush",@"archivebox",@"doc.on.doc",@"folder",@"speedometer",@"key",@"macwindow",@"heart.fill"];
        CGFloat widths[] = {68,88,100,84,85,96,86,61,60};
        NSMutableArray *tabs = [NSMutableArray array];
        CGFloat x = 6;
        for (NSInteger i=0;i<9;i++) {
            NSButton *b = [NSButton buttonWithTitle:titles()[i] target:self action:@selector(selectTab:)];
            b.tag = i;
            b.bordered = NO;
            b.imagePosition = NSImageAbove;
            b.image = [NSImage imageWithSystemSymbolName:icons[i] accessibilityDescription:nil];
            b.symbolConfiguration = [NSImageSymbolConfiguration configurationWithPointSize:21 weight:NSFontWeightRegular];
            b.frame = NSMakeRect(x,6,widths[i],60);
            b.wantsLayer = YES;
            b.layer.cornerRadius = 9;
            [b setAccessibilityLabel:titles()[i]];
            [_window.contentView addSubview:b];
            [tabs addObject:b];
            x += widths[i];
        }
        _tabs = tabs;
        NSBox *line = [NSBox new];
        line.boxType = NSBoxSeparator;
        line.frame = NSMakeRect(0,73,740,1);
        [_window.contentView addSubview:line];
        [self render];
        [_window center];
    } else [self render];
    [_window makeKeyAndOrderFront:nil];
}
- (void)action:(NSMenuItem *)item { cp_event((int)item.tag,NULL); }
- (void)documents:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *items = [event paramDescriptorForKeyword:keyDirectObject];
    NSURL *url = [[items descriptorAtIndex:1] coerceToDescriptorType:typeFileURL].fileURLValue;
    if (url.isFileURL) cp_event(8,url.path.fileSystemRepresentation);
}
@end

void cp_prepare(void) {
    @autoreleasepool {
        controller = [CPSettings new];
        // AppKit installs its own handlers while starting up. Register after that step,
        // before launch services delivers the first document.
        [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillFinishLaunchingNotification
            object:nil queue:nil usingBlock:^(__unused NSNotification *notification) {
                [NSAppleEventManager.sharedAppleEventManager setEventHandler:controller
                    andSelector:@selector(documents:reply:) forEventClass:kCoreEventClass andEventID:kAEOpenDocuments];
            }];
    }
}
void cp_install(void) {
    [prefs() registerDefaults:@{@"Method":@1,@"Level":@1,@"Toolbar":@YES,@"Subfolder":@YES}];
    NSMenu *main = NSApp.mainMenu;
    NSMenu *app = [main itemAtIndex:0].submenu;
    NSMenuItem *settings = [app insertItemWithTitle:@"Settings…" action:@selector(show:) keyEquivalent:@"," atIndex:1];
    settings.target = controller;
    NSMenu *file = [[NSMenu alloc] initWithTitle:@"File"];
    NSMenuItem *root = [main addItemWithTitle:@"File" action:NULL keyEquivalent:@""];
    root.submenu = file;
    NSArray *keys = @[@"o",@"n",@"e",@"t",@"i",@"r"];
    NSInteger i = 0;
    for (NSString *name in @[@"Open Archive…",@"New Archive…",@"Extract…",@"Test Archive…",@"Archive Information",@"Refresh Listing"]) {
        NSMenuItem *item = [file addItemWithTitle:name action:@selector(action:) keyEquivalent:keys[i]];
        item.tag = 2+i++;
        item.target = controller;
    }
    [file addItem:NSMenuItem.separatorItem];
    [file addItemWithTitle:@"Close Window" action:@selector(performClose:) keyEquivalent:@"w"];
}
void cp_show(void) { [controller show:nil]; }
int cp_read(const char *key) { return (int)[prefs() integerForKey:@(key)]; }
const char *cp_folder(void) { return [prefs() stringForKey:@"OutputFolder"].fileSystemRepresentation; }
void cp_hidden(bool shown) { [prefs() setBool:shown forKey:@"Hidden"]; }
void cp_finish(const char *path, bool reveal, bool folder) {
    if ([prefs() boolForKey:@"Sound"]) NSBeep();
    if (reveal) {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:folder relativeToURL:nil];
        if (folder) [NSWorkspace.sharedWorkspace openURL:url];
        else [NSWorkspace.sharedWorkspace activateFileViewerSelectingURLs:@[url]];
    }
}
