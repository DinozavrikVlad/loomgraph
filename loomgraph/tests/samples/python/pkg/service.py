import os

from .models import User
from pkg import util
from pkg.util import RETRIES

TIMEOUT = RETRIES * 2


def create(name):
    user = User()
    user.save()
    util.RETRIES
    return util.clean(os.path.join(name))
