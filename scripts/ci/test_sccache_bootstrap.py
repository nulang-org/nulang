import unittest, subprocess, tempfile, pathlib, os
SCRIPT=pathlib.Path(__file__).with_name("sccache-bootstrap.sh")
class Bootstrap(unittest.TestCase):
 def test_corrupt_archive_rejected(self):
  with tempfile.TemporaryDirectory() as d:
   p=pathlib.Path(d)/"bad"; p.write_bytes(b"corrupt")
   r=subprocess.run(["bash",str(SCRIPT),"verify",str(p)],capture_output=True)
   self.assertEqual(r.returncode,1)
   self.assertIn(b"checksum",r.stderr.lower())
 def test_disabled_fallback(self):
  r=subprocess.run(["bash",str(SCRIPT),"disabled"],capture_output=True)
  self.assertEqual(r.returncode,0)
  self.assertEqual(r.stdout,b"")
 def test_environment_disabled(self):
  r=subprocess.run(["bash",str(SCRIPT)],env=dict(os.environ,SCCACHE_ENABLED="0"),capture_output=True)
  self.assertEqual((r.returncode,r.stdout),(0,b""))
 def test_download_failure(self):
  self.fallback("curl","exit 7")
 def test_unsupported_architecture(self):
  self.fallback("uname","echo aarch64")
 def fallback(self,name,body):
  with tempfile.TemporaryDirectory() as d:
   p=pathlib.Path(d)/name; p.write_text("#!/bin/sh\n"+body+"\n"); p.chmod(0o755)
   r=subprocess.run(["bash",str(SCRIPT)],env=dict(os.environ,PATH=d+":"+os.environ["PATH"],SCCACHE_ENABLED="1"),capture_output=True)
   self.assertEqual((r.returncode,r.stdout),(0,b""))
 def test_ci_propagates_bootstrap_failure(self):
  pipeline=SCRIPT.parents[2]/".woodpecker/rust.yml"
  commands=[x.strip()[2:] for x in pipeline.read_text().splitlines() if x.strip().startswith("- ") and "RUSTC_WRAPPER=" in x]
  self.assertEqual(len(commands),1)
  command=commands[0].replace("bash scripts/ci/sccache-bootstrap.sh","false")
  r=subprocess.run(["bash","-ec",command+"; echo unsafe"],capture_output=True)
  self.assertNotEqual(r.returncode,0)
  self.assertNotIn(b"unsafe",r.stdout)
if __name__=="__main__": unittest.main()
