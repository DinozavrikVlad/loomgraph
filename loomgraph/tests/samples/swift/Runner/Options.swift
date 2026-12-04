@propertyWrapper
struct Option {
  var wrappedValue: String
  init(help: String) { wrappedValue = help }
}

struct Box<T> {
  init(_ value: T) {}
}

struct Settings {
  @Option(help: "Your name.") var name: String
  static let shared = Box<Int>(1)
}
