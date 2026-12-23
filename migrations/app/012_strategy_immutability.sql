CREATE TRIGGER immutable_strategy_delete BEFORE DELETE ON strategy_versions
BEGIN SELECT RAISE(ABORT,'immutable version'); END;
