using System.Collections.Concurrent;
using System.Runtime.ExceptionServices;

namespace DesktopBox.Services;

internal static class StaTaskRunner
{
    private sealed class StaWorker
    {
        private readonly BlockingCollection<Action> _queue = new();
        private readonly Thread _thread;

        public StaWorker()
        {
            _thread = new Thread(ProcessQueue)
            {
                IsBackground = true,
                Name = "DesktopBox Shell Icon STA"
            };
            _thread.SetApartmentState(ApartmentState.STA);
            _thread.Start();
        }

        public int ManagedThreadId => _thread.ManagedThreadId;

        public void Enqueue(Action action) => _queue.Add(action);

        private void ProcessQueue()
        {
            foreach (var action in _queue.GetConsumingEnumerable())
                action();
        }
    }

    // 系统图标刷新复用一个后台 STA，避免每个图标都创建 Thread/Join 句柄。
    private static readonly Lazy<StaWorker> SharedWorker = new(
        () => new StaWorker(), LazyThreadSafetyMode.ExecutionAndPublication);

    public static Task<T> Run<T>(Func<T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        var completion = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        SharedWorker.Value.Enqueue(() =>
        {
            try
            {
                completion.SetResult(action());
            }
            catch (Exception ex)
            {
                completion.SetException(ex);
            }
        });
        return completion.Task;
    }

    public static T RunSync<T>(Func<T> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        var worker = SharedWorker.Value;
        if (Environment.CurrentManagedThreadId == worker.ManagedThreadId)
            return action();

        T? result = default;
        ExceptionDispatchInfo? exception = null;
        using var completed = new ManualResetEventSlim();
        worker.Enqueue(() =>
        {
            try
            {
                result = action();
            }
            catch (Exception ex)
            {
                exception = ExceptionDispatchInfo.Capture(ex);
            }
            finally
            {
                completed.Set();
            }
        });
        completed.Wait();
        exception?.Throw();
        return result!;
    }
}
