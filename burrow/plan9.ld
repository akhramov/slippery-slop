/* Text goes right after the a.out header, data at the next 2 MB, as the kernel loads them. */
ENTRY(_start)
PHDRS
{
	text PT_LOAD FLAGS(5);
	data PT_LOAD FLAGS(6);
	tls PT_TLS FLAGS(4);
}
SECTIONS
{
	. = 0x200028;
	/* Holds the segment to that address, whatever the alignment of the code. */
	.head : { __no_crash_reason = .; QUAD(0) } :text
	.text : {
		*(.text.start) *(.text .text.*)
		__text_end = .;
		*(.rodata .rodata.*)
	} :text
	.eh_frame_hdr : { __eh_frame_hdr_start = .; *(.eh_frame_hdr) __eh_frame_hdr_end = .; } :text
	.eh_frame : { __eh_frame_start = .; KEEP(*(.eh_frame .eh_frame.*)) __eh_frame_end = .; } :text
	.gcc_except_table : { *(.gcc_except_table .gcc_except_table.*) } :text
	. = ALIGN(0x200000);
	.tdata : { __tdata_start = .; *(.tdata .tdata.*) __tdata_end = .; } :data :tls
	.tbss : { *(.tbss .tbss.*) } :data :tls
	.init_array : {
		__init_array_start = .;
		KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*))) KEEP(*(.init_array))
		__init_array_end = .;
	} :data
	.data : { *(.data.rel.ro .data.rel.ro.*) *(.got .got.plt) *(.data .data.*) } :data
	.bss : { *(.bss .bss.*) *(COMMON) } :data
	end = .;
	/DISCARD/ : { *(.comment) *(.note .note.*) }
	/* A char*: why the program crashed on purpose, if it is one that says so. */
	__crash_reason = DEFINED(gMozCrashReason) ? gMozCrashReason : __no_crash_reason;
}
