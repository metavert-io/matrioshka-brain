# The trainer. Needs uv (https://docs.astral.sh/uv/); everything runs from
# the locked environment (uv.lock).
#
#   make train [LABELS=path/to/labels.csv.gz] [OUT=out/train] [SEED=7]
#   make test            pytest
#   make check-fixture   train on the fixture and compare with expected_hash.txt
#   make fixture         regenerate the fixture export, its model and expected_hash.txt
#   make pairs [PAIRS=path/to/pairs.csv] [PAIRS_OUT=out/pairs]
#                        Wallet Forensics' pairwise model from `mb wallets pairs`
#   make check-pairs-fixture   train the pairs fixture and compare with its expected hash
#   make pairs-fixture   gzip the brain's pairs fixture export, train it, write its hash

UV ?= uv
RUN = $(UV) run --locked
LABELS ?= fixtures/labels.csv.gz
OUT ?= out/train
SEED ?= 7
COMMIT ?= auto

.PHONY: train test check-fixture fixture pairs check-pairs-fixture pairs-fixture

PAIRS ?= fixtures/pairs/pairs.csv.gz
PAIRS_OUT ?= out/pairs

train:
	$(RUN) python -m mb_trainer train --labels $(LABELS) --out $(OUT) --seed $(SEED) --commit $(COMMIT) --force

test:
	$(RUN) pytest

# The fixture artifact leaves the git commit out of its manifest, so its hash
# is the same at every commit (the expected hash is committed with it).
check-fixture:
	$(RUN) python -m mb_trainer train --labels fixtures/labels.csv.gz --out out/fixture-check --commit none --force --expect-hash fixtures/expected_hash.txt
	diff -r out/fixture-check/model fixtures/model

fixture:
	$(RUN) python -m mb_trainer fixture --out fixtures/labels.csv.gz
	$(RUN) python -m mb_trainer train --labels fixtures/labels.csv.gz --out out/fixture --commit none --force
	rm -rf fixtures/model
	cp -R out/fixture/model fixtures/model
	$(RUN) python -m mb_trainer hash fixtures/model > fixtures/expected_hash.txt
	cat fixtures/expected_hash.txt

# Wallet Forensics' pairwise model (PU learning on the brain's pairs export).
pairs:
	$(RUN) python -m mb_trainer pairs --pairs $(PAIRS) --out $(PAIRS_OUT) --seed $(SEED) --commit $(COMMIT) --force

check-pairs-fixture:
	$(RUN) python -m mb_trainer pairs --pairs fixtures/pairs/pairs.csv.gz --out out/pairs-check --commit none --force --expect-hash fixtures/pairs/expected_hash.txt
	diff -r out/pairs-check/model fixtures/pairs/model

# The export itself comes from the brain (a synthetic tape with planted
# operators): `FORENSICS_WRITE_PAIRS_FIXTURE=1 cargo test -p mb-service
# the_trainers_pairs_fixture` writes fixtures/pairs/pairs.csv and its
# sidecar; this gzips it (no timestamp), trains it and writes the hash.
pairs-fixture:
	$(RUN) python -c "import gzip,pathlib; p=pathlib.Path('fixtures/pairs/pairs.csv'); pathlib.Path('fixtures/pairs/pairs.csv.gz').write_bytes(gzip.compress(p.read_bytes(), 9, mtime=0)); p.unlink()"
	$(RUN) python -m mb_trainer pairs --pairs fixtures/pairs/pairs.csv.gz --out out/pairs-fixture --commit none --force
	rm -rf fixtures/pairs/model
	cp -R out/pairs-fixture/model fixtures/pairs/model
	$(RUN) python -m mb_trainer hash fixtures/pairs/model > fixtures/pairs/expected_hash.txt
	cat fixtures/pairs/expected_hash.txt
