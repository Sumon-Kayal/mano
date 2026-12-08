SUBDIRS =
BUILT_SOURCES =

dist_html_DATA = faq.html cheatsheet.html mano-background.svg

dist_man_MANS = mano.1 rmano.1
html_pages = mano.1.html rmano.1.html

if USE_NANORC
dist_man_MANS += manorc.5
html_pages += manorc.5.html
endif

mano.1.html: mano.1
	groff -t -mandoc -Thtml < $? > $@
manorc.5.html: manorc.5
	groff -t -mandoc -Thtml < $? > $@
rmano.1.html: rmano.1
	groff -t -mandoc -Thtml < $? > $@

if GROFF_HTML
BUILT_SOURCES += $(html_pages)
dist_html_DATA += $(html_pages)
endif

info_TEXINFOS = mano.texi

BUILT_SOURCES += mano.html
dist_html_DATA += mano.html

AM_MAKEINFOHTMLFLAGS = --no-split -c HEADERS=0

EXTRA_DIST = $(BUILT_SOURCES) $(info_TEXINFOS)
