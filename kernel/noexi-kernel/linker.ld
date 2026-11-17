
OUTPUT_FORMAT(elf64-x86-64)
OUTPUT_ARCH(i386:x86-64)

ENTRY(_start)

PHDRS
{
    text   PT_LOAD FLAGS(0x05);
    rodata PT_LOAD FLAGS(0x04);
    data   PT_LOAD FLAGS(0x06);
}

SECTIONS
{
    . = 0xffffffff80000000;

    /* Beginning of the kernel image */
    __kernel_start = .;

    .text : ALIGN(256)
    {
        *(.text .text.*)
    } :text

    . = ALIGN(4096);

    .rodata :
    {
        *(.rodata .rodata.*)
        *(.srodata .srodata.*)
    } :rodata

    . = ALIGN(4096);

    .data :
    {
        KEEP(*(.requests_start))
        KEEP(*(.requests))
        KEEP(*(.requests_end))

        *(.data .data.*)
        *(.sdata .sdata.*)

        /* Global offset table */
        *(.got .got.*)
    } :data

    /* Align uninitialised kernel storage */
    . = ALIGN(4096);

    /* Beginning of BSS */
    __bss_start = .;

    .bss (NOLOAD) : ALIGN(4096)
    {
        KEEP(*(.bss .bss.*))
        KEEP(*(.sbss .sbss.*))
        *(COMMON)
    } :data

    /* End of BSS */
    __bss_end = .;

    /* End of kernel image, aligned to 4 KiB */
    . = ALIGN(4096);
    __kernel_end = .;

    /DISCARD/ :
    {
        *(.eh_frame*)
        *(.note .note.*)
        *(.interp)
    }
}
