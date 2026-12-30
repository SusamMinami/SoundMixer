import unittest
from freeze_split import partition

def row(source, digest, frames):
    return {"source":source,"sha256":digest,"frames":frames,"file":source+digest}

class SplitTests(unittest.TestCase):
    def test_source_and_hash_isolation(self):
        rows=[row("a","same",100),row("b","same",100),row("b","another",200)]
        rows += [row(str(i),"unique"+str(i),200) for i in range(12)]
        result=partition(rows)
        self.assertEqual(result,partition(rows))
        self.assertEqual(sum(len(v) for v in result.values()),len(rows)-1)
        for field in ["source","group","sha256"]:
            members=[{x[field] for x in v} for v in result.values()]
            for i,a in enumerate(members):
                for b in members[i+1:]: self.assertFalse(a&b)
        self.assertTrue(any({x["sha256"] for x in v}>={"same","another"} for v in result.values()))
    def test_insufficient_groups(self):
        with self.assertRaises(AssertionError):
            partition([row("a","1",100),row("a","2",100)])
if __name__=="__main__": unittest.main()
