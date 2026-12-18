from pathlib import Path
import zipfile

# Flat files, explicit and implicit directories and Windows collision cases.
for stem,names in {
    "tree":["dir/sub/hello.txt","dir/","empty/","dir/other.txt"],
    "case":["dir/file","DIR/other"],
    "conflict":["dir/sub/file","dir"],
    "traversal":["ok/f","dir/../../outside"],
    "mixed":["ok/f",r"dir/..\outside"],
    "deep":["d/"*32+"file"],
}.items():
    with zipfile.ZipFile(Path(__file__).parent/(stem+".zip"),"w",zipfile.ZIP_DEFLATED) as z:
        for name in names:
            entry=zipfile.ZipInfo(name)
            entry.create_system=0
            entry.compress_type=zipfile.ZIP_DEFLATED
            z.writestr(entry,b"" if name.endswith("/") else b"hello")
