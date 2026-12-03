protocol Attaching {
  func attach()
}

struct Plugin: Attaching {
  func attach() {}
}

func helper() {}
