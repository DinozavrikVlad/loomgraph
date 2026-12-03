RETRIES = 3


def clean(text):
    return text.strip()[:RETRIES]


def open(path):
    return path
