# Entry points that are not cargo or npm. See trainer/README.md.
#
#   make train [LABELS=path/to/labels.csv.gz] [OUT=dir] [SEED=7]
#       trains on a label export (default: the trainer's fixture), writes the
#       artifact to OUT/model and prints its hash and a report.
#       STAGE=1 then stages OUT/model on the brain (`mb model stage`, owner:
#       MB_API and MB_OWNER_TOKEN as for any `mb` command) so an agent can
#       import it by hash; MB=<command> runs another `mb` (default: built here).
#
#   make evals [ONLY=1,4,14] [JUDGE=1]
#       agent evals against the local brain (see evals/README.md); run it
#       with the owner token in MB_OWNER_TOKEN. About $3 of Sonnet a run.

LABELS ?= trainer/fixtures/labels.csv.gz
OUT ?= trainer/out/train
SEED ?= 7
STAGE ?=
MB ?= cargo run --quiet -p mb-cli --bin mb --

.PHONY: train trainer-test trainer-check evals evals-test

train:
	$(MAKE) -C trainer train LABELS=$(abspath $(LABELS)) OUT=$(abspath $(OUT)) SEED=$(SEED)
	@if [ "$(STAGE)" = 1 ]; then $(MB) model stage "$(abspath $(OUT))/model"; fi

trainer-test:
	$(MAKE) -C trainer test

trainer-check:
	$(MAKE) -C trainer check-fixture

evals:
	python3 evals/run.py $(if $(ONLY),--only $(ONLY)) $(if $(JUDGE),--judge)

evals-test:
	python3 -m unittest discover -s evals
