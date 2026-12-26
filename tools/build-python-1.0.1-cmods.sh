#!/bin/sh
# Builds Python 1.0.1 with the C modules of Pyxidize 0.15.0 (strop,
# marshal, md5, pwd, grp, select, fcntl, socket, rotor, mpz, dbm), as the
# reference for conformance/cmods.
#
# usage: tools/build-python-1.0.1-cmods.sh SOURCE_DIR BUILD_DIR
#
# Runs tools/build-python-1.0.1.sh first, then compiles the extra modules
# and relinks. Needs, besides gcc-multilib, the 32-bit GNU MP and gdbm
# libraries (Debian: libgmp-dev:i386, libgdbm-dev:i386 and
# libgdbm-compat-dev:i386, the last for ndbm.h).
#
# mpzmodule.c was written for GNU MP 1; the edits below let it build with
# GNU MP 6. One behavior differs from GNU MP 1: mpz_div_2exp (>>) rounds
# toward minus infinity in GNU MP 6, toward zero in GNU MP 1.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
sh "$here/build-python-1.0.1.sh" "$1" "$2"
cd "$2"
# Types the module table names from outside their file.
sed -i 's/^static typeobject Rotortype = {/typeobject Rotortype = {/' Modules/rotormodule.c
sed -i "s/^static typeobject MPZtype = {/typeobject MPZtype = {/" Modules/mpzmodule.c
# GNU MP 6: the old names and struct fields.
sed -i \
	-e 's|^#define MPZ_GET_STR_BUG|/* MPZ_GET_STR_BUG off for GMP 6 */|' \
	-e 's|^#include "gmp.h"|#include <gmp.h>\n#undef mpz_div\n#define mpz_div mpz_tdiv_q\n#undef mpz_divmod\n#define mpz_divmod mpz_tdiv_qr\n#undef mpz_mod\n#define mpz_mod mpz_tdiv_r|' \
	-e 's/BITS_PER_MP_LIMB/GMP_LIMB_BITS/g' \
	-e 's/^mpz_invert(v)/mpzobj_invert(v)/; s|} /\* mpz_invert() \*/|} /* mpzobj_invert() */|' \
	-e 's/d1\.size/d1._mp_size/; s/d0\.size/d0._mp_size/; s/d0\.d\[0\]/d0._mp_d[0]/' \
	-e 's/res->size/res->_mp_size/g; s/s0\.size/s0._mp_size/; s/mod->size/mod->_mp_size/' \
	Modules/mpzmodule.c
grep -q 'mpz_invert' Modules/mpzmodule.c && sed -i 's/\bmpz_invert\b/mpzobj_invert/g' Modules/mpzmodule.c
cd Python
for m in md5module md5c pwdmodule socketmodule selectmodule fcntlmodule rotormodule mpzmodule dbmmodule; do
	ln -sf ../Modules/$m.c $m.c
done
ln -sf ../Modules/md5.h md5.h
cflags="-m32 -std=gnu89 -fcommon -w -O1 -I../Include -DHAVE_UNISTD_H=1 -DHAVE_SYS_SELECT_H=1 -DHAVE_SELECT=1 -DHAVE_PROTOTYPES=1"
for m in md5c pwdmodule socketmodule selectmodule fcntlmodule rotormodule mpzmodule dbmmodule; do
	gcc $cflags -c $m.c -o $m.o
done
# md5module.c's type declaration only works as its _AIX branch today.
gcc $cflags -D_AIX -c md5module.c -o md5module.o
lib="$(cd .. && pwd)/Lib"
gcc $cflags -DUSE_MARSHAL -DUSE_MATH -DUSE_POSIX -DUSE_REGEX -DUSE_ARRAY \
	-DUSE_STROP -DUSE_STRUCT -DUSE_TIME -DUSE_MD5 -DUSE_PWD -DUSE_GRP \
	-DUSE_SOCKET -DUSE_SELECT -DUSE_FCNTL -DUSE_ROTOR -DUSE_DBM -DUSE_MPZ \
	"-DPYTHONPATH=\".:$lib\"" -c version.c -o version.o
ar r libPython.a md5c.o md5module.o pwdmodule.o socketmodule.o selectmodule.o \
	fcntlmodule.o rotormodule.o mpzmodule.o dbmmodule.o version.o
gcc -m32 config.o libPython.a ../Objects/libObjects.a ../Parser/libParser.a \
	-L/usr/lib/i386-linux-gnu -lgdbm_compat -lgdbm -lgmp -ldl -lm -o python
echo "built $(pwd)/python"
