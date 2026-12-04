; A Terraform name is built from several labels (`resource "aws_instance" "web"`
; is `aws_instance.web`), which a query can't join: src/hcl.rs reads the
; whole file.
