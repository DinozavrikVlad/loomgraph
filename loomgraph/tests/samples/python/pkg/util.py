import uuid

RETRIES = 3
NAMESPACE_DNS = "dns"


def clean(text):
    return text.strip()[:RETRIES]


def open(path):
    return path


def namespace():
    # The module's constant, not this file's
    return uuid.NAMESPACE_DNS
