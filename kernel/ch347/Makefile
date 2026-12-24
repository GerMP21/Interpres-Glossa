# SPDX-FileCopyrightText: 2026 German Martinez
# SPDX-License-Identifier: GPL-2.0-only

# Builds the modules in src/ for KERNEL_SRC, once the patches are applied.

KERNEL_SRC ?= /lib/modules/$(shell uname -r)/build

# The same compiler family as the kernel that will load them, not the running one.
ifneq ($(shell grep -s '^CONFIG_CC_IS_CLANG=y' $(KERNEL_SRC)/include/config/auto.conf),)
COMPILER := LLVM=1
endif

all:
	$(MAKE) -C $(KERNEL_SRC) M=$(CURDIR)/src $(COMPILER) modules
clean:
	$(MAKE) -C $(KERNEL_SRC) M=$(CURDIR)/src $(COMPILER) clean

.PHONY: all clean
