#!/bin/sh
# Builds Python 1.0.1 from its sources as a reference interpreter, so that
# Pyxidize's output can be compared with 1.0.1's line by line.
#
# usage: tools/build-python-1.0.1.sh SOURCE_DIR BUILD_DIR
#
# SOURCE_DIR is a 1.0.1 source tree (the cvs2svn tag `release101` of
# CPython). BUILD_DIR is created; the interpreter ends up at
# BUILD_DIR/Python/python. Needs gcc with 32-bit support (gcc-multilib):
# 1.0.1's ints are C longs, 32 bits on the machines of its time, and its
# own tests expect that.
#
# Today's compilers and C library need a few shims, all applied to the copy
# in BUILD_DIR, never to SOURCE_DIR. They are listed below.
set -eu
src=$1
out=$2
rm -rf "$out"
cp -r "$src" "$out"
cd "$out"
sh ./configure > configure.log 2>&1
cp Makefile.in Makefile
# Headers renamed or missing in the tag.
echo '#include "myproto.h"' > Include/PROTO.h
printf '#define SIGTYPE void\n#define SIGTYPE_VOID 1\n' > Include/sigtype.h
cat > Include/fgetsintr.h <<'H'
/* fgets without interrupt handling */
#include <stdio.h>
#include "errcode.h"
static int fgets_intr(char *buf, int size, FILE *fp)
{
	if (fgets(buf, size, fp) == NULL)
		return E_EOF;
	return E_OK;
}
H
# Clashes with today's C library and compiler rules.
sed -i -E 's/\bgetline\(/py1_getline(/g; s/filepy1_getline\(/filegetline(/g' Objects/fileobject.c
sed -i 's/^static grammar gram = {/grammar gram = {/' Parser/metagrammar.c
sed -i 's/	va_list va = \*p_va;/	va_list va; va_copy(va, *p_va);/; s/	\*p_va = va;/	va_copy(*p_va, va);/' Python/modsupport.c
sed -i 's/getpgrp(0)/getpgrp()/; s/setpgrp(0, 0)/setpgrp()/; s/^#if i386 \&\& ! _SEQUENT_/#if 0/' Modules/posixmodule.c
sed -i '0,/#include/s//#include <time.h>\n#include/' Modules/timemodule.c
# The module sources live in Modules/ but Python/Makefile builds them in
# Python/; the tag's Modules/version.c is truncated, so the module table
# comes from Modules/config.c.in.
for m in arraymodule mathmodule parsermodule posixmodule regexmodule regexpr stropmodule structmodule timemodule; do
	ln -sf ../Modules/$m.c Python/$m.c
done
ln -sf ../Modules/regexpr.h Python/regexpr.h
cp Modules/config.c.in Python/version.c
sed -i '/#define USE_GRP\|#define USE_PWD\|#define USE_SELECT\|#define USE_SOCKET/d' Python/version.c
echo '/* empty: the module table is in version.c */' > Python/config.c
lib="$(pwd)/Lib"
for m in Parser/Makefile Objects/Makefile Python/Makefile; do
	sed -i "s|^CC=.*|CC=		gcc -m32|; s|^INCLDIR=.*|INCLDIR=	../Include|; s|-DHAVE_LIBREADLINE=1||; s|-DHAVE_READLINE=1||" $m
	sed -i "s|^OPT=.*|OPT=		-std=gnu89 -fcommon -w -O1 -DUSE_MARSHAL -DUSE_MATH -DUSE_POSIX -DUSE_REGEX -DUSE_ARRAY -DUSE_STROP -DUSE_STRUCT -DUSE_TIME -DPYTHONPATH=\\\\\".:$lib\\\\\"|" $m
done
sed -i 's|^LIBS=.*|LIBS=		-ldl -lm|' Python/Makefile
# The top-level Makefile would run configure again and undo the edits
# above, so build the directories one by one.
for d in Parser Grammar Objects Python; do
	(cd $d && make -k all) >> make.log 2>&1 || true
done
cd Python
ar d libPython.a frozenmain.o 2>/dev/null || true
gcc -m32 -c config.c -o config.o
gcc -m32 config.o libPython.a ../Objects/libObjects.a ../Parser/libParser.a -ldl -lm -o python
echo "built $(pwd)/python"
