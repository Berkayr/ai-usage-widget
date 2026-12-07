The predev and prebuild scripts copy the selected Fontsource WOFF2 files and
their complete OFL license texts into this directory after `npm install`.
Keep these generated assets local to the application bundle; do not replace
them with remote font URLs.

Inter Variable is bundled as WOFF2 from the locally installed Inter font distribution. Run `woff2_compress InterVariable.ttf` and name the output `inter-variable.woff2` when updating it. The sans-serif themes use this local font under OFL-Inter.txt.
