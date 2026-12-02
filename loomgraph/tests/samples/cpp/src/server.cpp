#include "../include/net/socket.h"
#include "log.h"

class Server : public net::Socket {
 public:
  void start() {
    open();
    log_line("up");
    std::move(1);
  }
};

int main() {
  auto s = new Server();
  s->start();
  net::connect(1);
  return 0;
}
