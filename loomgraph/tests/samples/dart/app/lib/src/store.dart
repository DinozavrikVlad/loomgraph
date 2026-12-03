import 'dart:io';

class Store {
  final Cache cache;
  Store(this.cache);

  void add(String key) {}
  void close() {}

  Future<Cache> open() async => cache;

  Future<void> flush(Socket socket) async {
    final opened = await open();
    opened.close();
    cache.close();
    socket.add([1]);
    final made = Store.named();
    made.close();
  }

  factory Store.named() => Store(const Cache());
}

class Cache {
  const Cache();
  void close() {}
}

abstract class Executor {
  Future<void> shut();
}

abstract class Conn implements Executor {
  Future<Cache> prepare();
}

class Auth {
  late final Store _store;

  void step() {
    _store.close();
  }
}

void check(void Function(void Function()) tearDown) {
  late Conn conn;
  tearDown(() => conn.shut());
  Future<void> run() async {
    final made = await conn.prepare();
    made.close();
  }
}
