class Base:
    def validate(self):
        return True


class User(Base):
    def save(self):
        self.validate()


class Kind:
    ADMIN = "admin"
    GUEST = "guest"

    @classmethod
    def default(cls):
        return cls.GUEST

    def is_admin(self, kind):
        return kind == self.ADMIN


GUEST = Kind.GUEST
