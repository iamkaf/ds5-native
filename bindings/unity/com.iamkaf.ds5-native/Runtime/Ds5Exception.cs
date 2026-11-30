using System;

namespace Ds5Native
{

    /// <summary>A native call failed. <see cref="Status"/> is the <c>ds5_status</c>; the message is <c>ds5_last_error()</c>.</summary>
    public sealed class Ds5Exception : Exception
    {
        public Status Status { get; }

        public Ds5Exception(Status status, string message)
            : base(string.IsNullOrEmpty(message) ? $"ds5-native call failed with status {status}" : message)
        {
            Status = status;
        }
    }
}
