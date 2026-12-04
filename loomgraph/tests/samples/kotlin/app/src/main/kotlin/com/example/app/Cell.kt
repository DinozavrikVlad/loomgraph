package com.example.app

class Cell private constructor(val text: String) {
    class Builder(val text: String) {
        fun build(): Cell = Cell(text)
    }
}

fun Cell(text: String, body: Cell.Builder.() -> Unit = {}): Cell = Cell.Builder(text).build()

fun row(): Cell = Cell("a") { build() }
