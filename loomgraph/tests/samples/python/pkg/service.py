import os

from .models import User
from pkg import util


def create(name):
    user = User()
    user.save()
    return util.clean(os.path.join(name))
