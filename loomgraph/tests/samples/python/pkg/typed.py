from typing import Callable, Optional, TypeVar

from .models import User


class Report:
    def save(self):
        return self

    def render(self) -> "User":
        return User()


class Editor:
    owner: User

    def __init__(self, report: Report):
        self.report = report
        self.draft = Report()
        self.owner = User()

    def by_parameter(self, user: User):
        user.save()

    def by_field(self):
        self.report.save()

    def by_class_annotation(self):
        self.owner.validate()

    def untyped(self, other):
        other.save()

    def annotated(self):
        found: Report = lookup()
        found.save()

    def returned(self):
        Report().render().save()

    def optional(self):
        make().save()

    def loop(self):
        for item in []:
            item.save()

    def function_value(self):
        cli.save()


class Draft(Report):
    def save(self):
        super().save()


def lookup():
    return None


def make() -> Optional[Report]:
    return None


@staticmethod
def cli():
    pass


def reads():
    open("x")


R = TypeVar("R", bound=Report)


def report() -> Callable[[Callable[..., None]], Report]:
    return lambda f: Report()


def bound_report() -> Report | Callable[..., R]:
    return Report()


@report()
def daily():
    pass


@bound_report()
def weekly():
    pass


def decorated():
    daily.save()
    weekly.render()
