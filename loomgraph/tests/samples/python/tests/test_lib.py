import lib
from lib import run, stop


def test_module():
    lib.run()
    lib.Runner().start()


def test_names():
    run()
    stop()


def test_decorated():
    @lib.wrap()
    def inner():
        pass
