CARGO ?= cargo
MAKE ?= make
BUILD ?= build
TARGET ?= x86_64-unknown-uefi
PROFILE ?= release
BOOTLOADER ?= ../Zuse-Bootloader

.PHONY: all kernel bootloader image iso vmware run headless run-iso headless-iso test test-vmware clean release python

all: image

kernel:
	$(CARGO) build --profile $(PROFILE) --target $(TARGET)

bootloader:
	$(MAKE) -C $(BOOTLOADER)

python:
	BUILD=$(abspath $(BUILD)) ./scripts/build-python.sh

image: kernel
	BUILD=$(abspath $(BUILD)) TARGET=$(TARGET) PROFILE=$(PROFILE) BOOTLOADER=$(abspath $(BOOTLOADER)) ./scripts/mkimage.sh

iso: image
	BUILD=$(abspath $(BUILD)) ./scripts/mkiso.sh

vmware: image
	BUILD=$(abspath $(BUILD)) ./scripts/mkvmware.sh

run: image
	BUILD=$(abspath $(BUILD)) ./scripts/qemu.sh

headless: image
	BUILD=$(abspath $(BUILD)) HEADLESS=1 ./scripts/qemu.sh

run-iso: iso
	ISO=$(abspath $(BUILD))/zuse.iso BUILD=$(abspath $(BUILD)) ./scripts/qemu.sh

headless-iso: iso
	ISO=$(abspath $(BUILD))/zuse.iso BUILD=$(abspath $(BUILD)) HEADLESS=1 ./scripts/qemu.sh

test: image
	BUILD=$(abspath $(BUILD)) ./scripts/test.sh

test-vmware: vmware
	BUILD=$(abspath $(BUILD)) ./scripts/test-vmware.sh

release: iso vmware

clean:
	$(CARGO) clean
	rm -rf $(BUILD)
