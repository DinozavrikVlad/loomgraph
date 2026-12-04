package com.example.app

import com.example.app.util.Strings
import com.example.app.util.Strings.trim
import org.slf4j.Logger
import scala.collection.mutable

class Runner(store: Store, worker: Thread) extends Base with Plugin {
  private val lines: List[String] = List()
  private val helper = new Helper()

  override def run(): Unit = {
    start(Strings.Max)
    this.stop()
    log(Strings.upper(trim(" go ")))
    new Helper().help(lines.size)
    store.save(Point(1, 2))
  }

  override def name: String = "runner"

  def start(width: Int): Unit = {}

  // A method of the declared type: of a local, a member, a case, and an
  // extension method of the type.
  def assist(): Unit = {
    val local = new Helper()
    local.help(2)
  }

  def assistMember(): Unit = this.helper.help(3)

  def assistCase(item: Any): Unit = item match {
    case found: Helper => found.help(6)
    case _ =>
  }

  def assistExtension(): Unit = helper.twice()

  // What a method of the tree returns, by its declared type.
  def chain(): Unit = new Helper().again().help(4)

  def fromCall(): Unit = {
    val made = Runner.make()
    made.help(5)
  }

  // Methods named like the tree's, on a type from outside it, on a literal
  // and on a closure's parameter: no edge.
  def halt(): Unit = {
    worker.stop()
    " go ".trim()
    lines.map(x => x.help(7))
  }

  // A function local to a method is seen only there; a parameter that
  // holds a function is a value.
  def repeat(twice: Int => Unit): Unit = {
    def step(n: Int): Unit = twice(n)
    step(1)
  }

  private def stop(): Unit = {}
}

object Runner {
  def make(): Helper = new Helper()
}

class Helper {
  def help(n: Int): Unit = {}

  def again(): Helper = this
}

// `super` is the one class extended.
class Special extends Helper {
  override def help(n: Int): Unit = super.help(n)
}

case class Point(x: Int, y: Int)

class Store {
  def save(p: Point): Unit = {}
}

extension (h: Helper) def twice(): Unit = {
  h.help(1)
  h.help(1)
}
