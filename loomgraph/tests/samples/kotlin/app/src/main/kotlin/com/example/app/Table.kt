package com.example.app

class Table {
    fun cells(): Int = 0

    class Builder {
        fun add(): Builder = this
        fun build(): Table = Table()
    }
}

class Row {
    class Builder {
        fun build(): Row = Row()
    }
}

fun Table.print() {
    cells()
}

fun table(): Table = Table.Builder().apply { }.add().build()

fun grid(body: Table.Builder.() -> Unit) {}

fun layout() {
    grid {
        with(Row()) {
            add()
        }
    }
}
