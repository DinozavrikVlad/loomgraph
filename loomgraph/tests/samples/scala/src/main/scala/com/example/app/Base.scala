package com.example.app

trait Named {
  def name: String
}

trait Plugin extends Named {
  def run(): Unit
}

abstract class Base {
  def run(): Unit

  protected def log(line: String): Unit = {
    println(line)
    // Another method's local function: no edge.
    step(0)
  }
}
