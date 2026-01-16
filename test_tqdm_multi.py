#!/usr/bin/env python3
"""Multi-progress bar test with tqdm"""
import time
import random
from concurrent.futures import ThreadPoolExecutor
from tqdm import tqdm

def worker(task_id, total):
    """Simulate a task with progress"""
    pbar = tqdm(
        total=total,
        desc=f"Task {task_id:02d}",
        position=task_id,
        leave=True,
        ncols=80
    )
    for _ in range(total):
        time.sleep(random.uniform(0.01, 0.05))
        pbar.update(1)
    pbar.close()
    return task_id

def main():
    num_tasks = 15
    print(f"\n{'='*60}")
    print(f"  Running {num_tasks} parallel progress bars with tqdm")
    print(f"{'='*60}\n")
    
    # Create space for progress bars
    print("\n" * num_tasks)
    
    tasks = [(i, random.randint(50, 100)) for i in range(num_tasks)]
    
    with ThreadPoolExecutor(max_workers=num_tasks) as executor:
        futures = [executor.submit(worker, tid, total) for tid, total in tasks]
        results = [f.result() for f in futures]
    
    # Move cursor below all progress bars
    print("\n" * 2)
    print(f"{'='*60}")
    print(f"  All {len(results)} tasks completed!")
    print(f"{'='*60}")

if __name__ == "__main__":
    main()
