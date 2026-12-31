"""Build the offline helper payload, allowing upgrades only from known builds."""
from pathlib import Path
import sys
import hashlib

plugin = Path("packaging/console/OrbitDrive.nso").read_bytes()
assert plugin[:4] == b"NSO0"
def array(data):
    return "{" + ",".join(map(str, data)) + "}"
known = [
    (209800, "3c6909aeea17f2659b9a5a506dee4f5776fa026fe1b6b750ce5f5e78165f3d30"),
    (208753, "ba2d80e392677c447c681ac6db758af525cc0e00e504099dad2d686661326107"),
    (186217, "86e2e585cbe7569edc09046b6edebea307d28f57c2ce78597de6459a459dd1ab"),
    (200355, "b16e8017eca7654c10defe4986fcd9ad1da4373fb8469f25e3d9fea2f53641c9"),
    (201682, "539ced2a7865a874182589539a71fa9faebeea934b4e1b16ee2ecd19257de740"),
]
with Path(sys.argv[1]).open("w") as header:
    print("static const unsigned char plugin_bytes[] =",array(plugin),";",file=header)
    print("static const struct {unsigned size; unsigned char digest[32];} prior_builds[] = {",file=header)
    for size,digest in known:
        assert size <= len(plugin)
        print("{",size,",",array(bytes.fromhex(digest)),"},",file=header)
    print("};",file=header)
print("OrbitDrive",hashlib.sha256(plugin).hexdigest())
