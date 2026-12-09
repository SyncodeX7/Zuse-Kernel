CARGO ?= cargo
MAKE ?= make
BUILD ?= build
TARGET ?= x86_64-unknown-uefi
PROFILE ?= release
BOOTLOADER ?= ../My-UEFI-Bootloader

.PHONY: all kernel bootloader image run headless test clean

all: image

kernel:
	$(CARGO) build --profile $(PROFILE) --target $(TARGET)

bootloader:
	$(MAKE) -C $(BOOTLOADER)

image: kernel
	BUILD=$(abspath $(BUILD)) TARGET=$(TARGET) PROFILE=$(PROFILE) BOOTLOADER=$(abspath $(BOOTLOADER)) ./scripts/mkimage.sh

run: image
	BUILD=$(abspath $(BUILD)) ./scripts/qemu.sh

headless: image
	BUILD=$(abspath $(BUILD)) HEADLESS=1 ./scripts/qemu.sh

test: image
	BUILD=$(abspath $(BUILD)) ./scripts/test.sh

clean:
	$(CARGO) clean
	rm -rf $(BUILD)
