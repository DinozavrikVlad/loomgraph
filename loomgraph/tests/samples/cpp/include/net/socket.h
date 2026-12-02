#pragma once
#define PORT 8080

namespace net {
class Socket {
 public:
  void open();
  void close() { reset(); }
  void reset();
};

int connect(int port);
}
