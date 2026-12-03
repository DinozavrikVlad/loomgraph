import 'dart:async';
import 'package:flutter/material.dart';
import 'package:app/models/user.dart';
import 'src/util.dart' as util;

void main() {
  final u = User(util.clean(' a '));
  u.save();
  util.shout('x');
  runApp(const App());
}

class App extends StatelessWidget {
  const App();

  @override
  Widget build(BuildContext context) {
    return Text(helper());
  }
}

String helper() => 'x';
