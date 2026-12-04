struct Spec {
  enum Item {
    case short(String)
    case custom(String)
  }

  static func custom(_ name: String) -> Spec { Spec() }
  init() {}
}

extension Spec: ExpressibleByArrayLiteral {
  init(arrayLiteral items: Item...) {}
}

struct Help {
  init(_ text: String) {}
}

@propertyWrapper
struct Flag {
  var wrappedValue: Bool
  init(name: Spec, help: Help? = nil) { wrappedValue = false }
}

// `custom` is both a function of `Spec` and a case of `Spec.Item`: the
// place of `.custom(…)` says which.
struct Options {
  @Flag(name: .custom("v"), help: .init("Verbose.")) var verbose: Bool
  @Flag(name: [.custom("q"), .short("q")]) var quiet: Bool

  func make(name: Spec) {}

  func all() -> Spec {
    make(name: .custom("x"))
    let spec: Spec = .custom("s")
    _ = spec
    return .custom("y")
  }

  func items() -> [Spec.Item] {
    [.custom("z")]
  }
}
