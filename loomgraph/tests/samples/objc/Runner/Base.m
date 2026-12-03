#import <Foundation/Foundation.h>

@interface Base : NSObject
- (void)run;
@end

@implementation Base
- (void)run {
  log_line("run");
}
@end

void log_line(const char *text) {
  NSLog(@"%s", text);
}
