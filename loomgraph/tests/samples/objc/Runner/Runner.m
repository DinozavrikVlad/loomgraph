#import "Plugin.h"
@import UIKit;

@interface Runner : Base <Plugin>
+ (instancetype)shared;
- (void)start:(int)n with:(id)x;
@end

@implementation Runner
+ (instancetype)shared {
  return [[self alloc] init];
}

- (void)start:(int)n with:(id)x {
  [self stop];
  [self run];
  [[Runner shared] start:n with:nil];
  log_line("start");
}
@end

@implementation Runner (Stopping)
- (void)stop {
}
@end
