import UIKit
import Flutter

class Base {
  func setup() {}
}

class AppDelegate: Base {
  func application() -> Bool {
    setup()
    self.register()
    let p = Plugin()
    p.attach()
    return true
  }
}

extension AppDelegate {
  func register() {
    helper()
  }
}
