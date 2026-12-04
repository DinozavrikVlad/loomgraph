import os

from .models import GUEST, Kind, User
from pkg import util
from pkg.util import RETRIES

TIMEOUT = RETRIES * 2


def create(name):
    user = User()
    user.save()
    util.RETRIES
    Kind.ADMIN
    GUEST
    return util.clean(os.path.join(name))
