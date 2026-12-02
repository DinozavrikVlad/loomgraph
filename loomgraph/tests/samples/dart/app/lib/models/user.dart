abstract class Named {
  String get label;
}

mixin Greets {
  String greet() => 'hi';
}

class Base {
  void validate() {}
}

class User extends Base with Greets implements Named {
  final String name;
  User(this.name);

  @override
  String get label => name;

  void save() {
    validate();
    greet();
  }
}

const maxUsers = 10;
