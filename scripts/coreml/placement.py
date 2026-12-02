"""Where each op of the converted model runs, and how fast it is on the Neural Engine and on the CPU."""
import sys
import time
from collections import Counter

import coremltools as ct
import numpy as np
from coremltools.models.compute_plan import MLComputePlan
from coremltools.models.compute_device import MLNeuralEngineComputeDevice, MLCPUComputeDevice, MLGPUComputeDevice

PATH = sys.argv[1]
SEQ_LEN = 512
RUNS = 30

loaded = ct.models.MLModel(PATH, compute_units=ct.ComputeUnit.CPU_AND_NE)  # keeps the compiled copy alive
compiled = loaded.get_compiled_model_path()
plan = MLComputePlan.load_from_path(path=compiled, compute_units=ct.ComputeUnit.CPU_AND_NE)
program = plan.model_structure.program
devices = Counter()
for function in program.functions.values():
    for op in function.block.operations:
        usage = plan.get_compute_device_usage_for_mlprogram_operation(op)
        if usage is None:
            continue
        device = usage.preferred_compute_device
        name = "ANE" if isinstance(device, MLNeuralEngineComputeDevice) else "GPU" if isinstance(device, MLGPUComputeDevice) else "CPU" if isinstance(device, MLCPUComputeDevice) else type(device).__name__
        devices[name] += 1
print("ops by device:", dict(devices))

feed = {"input_ids": np.ones((1, SEQ_LEN), dtype=np.int32), "attention_mask": np.ones((1, SEQ_LEN), dtype=np.int32)}
for units in (ct.ComputeUnit.CPU_AND_NE, ct.ComputeUnit.CPU_ONLY):
    model = ct.models.MLModel(PATH, compute_units=units)
    model.predict(feed)
    start = time.perf_counter()
    for _ in range(RUNS):
        model.predict(feed)
    print(f"{units.name}: {(time.perf_counter() - start) / RUNS * 1000:.1f} ms per 512-token chunk")
