// Offline macOS smoke test. Run in a fresh directory as described in docs/web-clipper.md.
// Load only in-memory documents. Exercise the real bookmark URLs and WebKit downloads.
#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

static NSString *const article =
    @"<!doctype html><meta charset=utf-8><title>Coast · Ålesund</title>"
     "<nav>outside</nav><article><h2>Harbour notes</h2>"
     "<p>Skip Read <strong>these</strong> <a href='/guide?lang=nb'>directions</a>"
     " near <img alt='Buoy'> trailing</p><aside>omit</aside>"
     "<form><input value=ignore></form><img alt='Missing' src='data:image/png;base64,broken'>"
     "<p>Follow <em>west</em>. <code>north_south()</code></p>"
     "<ul><li>Harbour<ol><li>First<ul><li>Deep</li></ul><p>Still first</p></li>\n"
     "  <li>Second</li></ol><p>Still harbour</p></li>\n  <li>Bay</li></ul>"
     "<pre><code>one\n\n\n  \n  two\n</code></pre></article>"
     "<script>const c=document.createElement('canvas');c.width=48;c.height=32;"
     "const pen=c.getContext('2d');pen.fillStyle='#5083ac';pen.fillRect(0,0,48,32);"
     "pen.fillStyle='#ff9f20';pen.fillRect(18,8,12,16);"
     "document.querySelector('p img').src=c.toDataURL()</script>";

static void check(BOOL valid, NSString *message) {
    if (!valid) {
        NSLog(@"Failed: %@", message);
        exit(1);
    }
}

@interface ClipTest : NSObject <WKNavigationDelegate, WKDownloadDelegate, WKUIDelegate>
@property WKWebView *web;
@property NSURL *output;
@property NSDictionary *scripts;
@property NSArray *modes;
@property NSUInteger index;
@property double started;
@end

@implementation ClipTest
- (void)capture {
    NSString *mode = self.modes[self.index];
    NSData *json = [NSJSONSerialization dataWithJSONObject:self.scripts[mode]
        options:NSJSONWritingFragmentsAllowed error:NULL];
    NSString *url = [[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding];
    NSMutableString *js = [NSMutableString new];
    if ([mode isEqual:@"selection"]) {
        [js appendString:@"const r=document.createRange();"
            "r.setStart(document.querySelector('p').firstChild,5);"
            "r.setEndAfter(document.querySelector('p img'));getSelection().addRange(r);"];
    }
    [js appendFormat:@"location.href=%@;", url];
    if ([mode isEqual:@"image"]) {
        [js appendString:@"setTimeout(()=>document.querySelector('p img').click(),60);"];
    }
    self.started = NSDate.timeIntervalSinceReferenceDate;
    [self.web evaluateJavaScript:js completionHandler:^(id value, NSError *error) {
        check(!error, error.localizedDescription);
    }];
}

- (void)webView:(WKWebView *)web didFinishNavigation:(WKNavigation *)navigation {
    if (self.scripts) {
        [self capture];
        return;
    }
    [web evaluateJavaScript:@"Object.fromEntries([...document.querySelectorAll('nav:first-of-type a')]"
        ".map(a=>[a.dataset.mode,a.href]))" completionHandler:^(id scripts, NSError *error) {
        check(!error && [scripts count] == 4, @"bookmark URLs");
        self.scripts = scripts;
        [web loadHTMLString:article baseURL:[NSURL URLWithString:@"https://coast.invalid/journal"]];
    }];
}

- (void)webView:(WKWebView *)web runJavaScriptAlertPanelWithMessage:(NSString *)message
    initiatedByFrame:(WKFrameInfo *)frame completionHandler:(void (^)(void))done {
    check([self.modes[self.index] isEqual:@"image"], message);
    done();
}

- (void)webView:(WKWebView *)web decidePolicyForNavigationAction:(WKNavigationAction *)action
    decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSURL *url = action.request.URL;
    if (action.shouldPerformDownload && [url.scheme isEqual:@"blob"]) {
        decide(WKNavigationActionPolicyDownload);
    } else {
        check([url.scheme isEqual:@"about"] || [url.scheme isEqual:@"javascript"] ||
              [url.host isEqual:@"coast.invalid"], @"unexpected navigation");
        decide(WKNavigationActionPolicyAllow);
    }
}

- (void)webView:(WKWebView *)web navigationAction:(WKNavigationAction *)action
    didBecomeDownload:(WKDownload *)download {
    download.delegate = self;
}

- (NSURL *)destination {
    NSString *name = [self.modes[self.index] stringByAppendingString:@".ristaclip"];
    return [self.output URLByAppendingPathComponent:name];
}

- (void)download:(WKDownload *)download decideDestinationUsingResponse:(NSURLResponse *)response
    suggestedFilename:(NSString *)filename completionHandler:(void (^)(NSURL *))accept {
    check([filename.pathExtension isEqual:@"ristaclip"], @"file extension");
    accept(self.destination);
}

- (void)downloadDidFinish:(WKDownload *)download {
    NSString *mode = self.modes[self.index];
    NSData *data = [NSData dataWithContentsOfURL:self.destination];
    NSDictionary *clip = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    NSString *body = clip[@"markdown"];
    NSArray *images = clip[@"images"];
    check([clip[@"source"] isEqual:@"https://coast.invalid/journal"] &&
          [clip[@"title"] isEqual:@"Coast · Ålesund"] && [clip[@"created"] length], @"metadata");
    if ([mode isEqual:@"bookmark"]) {
        check(!body.length && !images.count, @"bookmark");
    } else {
        check([images[0][@"png"] hasPrefix:@"iVBOR"] && [body containsString:@"{{image:1}}"], @"PNG");
        if ([mode isEqual:@"image"]) {
            check([body isEqual:@"{{image:1}}"], @"image only");
        } else {
            check([body containsString:@"**these** [directions](<https://coast.invalid/guide?lang=nb>)"],
                  @"absolute link and emphasis");
            if ([mode isEqual:@"selection"]) {
                check([body hasPrefix:@"Read"] && [body hasSuffix:@"{{image:1}}"] &&
                      images.count == 1, @"selection boundaries");
            } else {
                check([body hasPrefix:@"## Harbour notes"] && [body containsString:@"*west*"] &&
                      [body containsString:@"north_south()"] && ![body containsString:@"omit"] &&
                      images[1][@"png"] == NSNull.null, @"article and unavailable image");
                BOOL lists = [body containsString:@"- Harbour\n\n  1. First\n\n     - Deep\n\n"
                    "     Still first\n  1. Second\n\n  Still harbour\n- Bay"];
                BOOL code = [body containsString:@"```\none\n\n\n  \n  two\n```"];
                check(lists && code, [NSString stringWithFormat:@"nested lists=%d, literal code=%d", lists, code]);
            }
        }
    }
    NSLog(@"%@ passed in %.1f ms", mode, (NSDate.timeIntervalSinceReferenceDate - self.started) * 1000);
    if (++self.index == self.modes.count) exit(0);
    [self capture];
}
@end

int main(int argc, const char **argv) {
    @autoreleasepool {
        check(argc == 2, @"pass an empty output folder");
        [NSApplication sharedApplication];
        [NSApp setActivationPolicy:NSApplicationActivationPolicyProhibited];
        WKWebViewConfiguration *config = [WKWebViewConfiguration new];
        config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
        ClipTest *test = [ClipTest new];
        test.output = [NSURL fileURLWithPath:@(argv[1])];
        test.modes = @[@"article", @"selection", @"image", @"bookmark"];
        test.web = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 780, 680) configuration:config];
        test.web.navigationDelegate = test;
        test.web.UIDelegate = test;
        NSString *setup = [NSString stringWithContentsOfFile:@"docs/web-clipper.html"
            encoding:NSUTF8StringEncoding error:NULL];
        check(setup != nil, @"run from the repository root");
        [test.web loadHTMLString:setup baseURL:nil];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 20*NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            check(NO, [@"timeout in " stringByAppendingString:test.modes[test.index]]);
        });
        [NSApp run];
    }
}
