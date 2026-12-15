# The trainer. Needs uv (https://docs.astral.sh/uv/); everything runs from
# the locked environment (uv.lock).
#
#   make train [LABELS=path/to/labels.csv.gz] [OUT=out/train] [SEED=7]
#   make test            pytest
#   make check-fixture   train on the fixture and compare with expected_hash.txt
#   make fixture         regenerate the fixture export, its model and expected_hash.txt

UV ?= uv
RUN = $(UV) run --locked
LABELS ?= fixtures/labels.csv.gz
OUT ?= out/train
SEED ?= 7
COMMIT ?= auto

.PHONY: train test check-fixture fixture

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
