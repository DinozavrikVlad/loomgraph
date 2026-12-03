class Base:
    def validate(self):
        return True


class User(Base):
    def save(self):
        self.validate()
