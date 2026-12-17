<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Processor;

/**
 * Reduces a log context container to a form that can be redacted by key:
 * - an array is returned as is;
 * - a throwable becomes its class, file and line, and its message is dropped;
 * - a JsonSerializable object becomes its array form, a scalar form is wrapped under `value`,
 *   and its class name replaces it when `jsonSerialize()` throws;
 * - a Stringable object becomes its string form, or its class name when `__toString()` throws;
 * - a date-time is kept;
 * - any other object becomes its class name.
 */
final class ObjectReducer
{
    /**
     * @param array<int|string, array|object|scalar|null>|object $value
     *
     * @return array<int|string, array|object|scalar|null>|object|string
     */
    public function reduce(array|object $value): array|object|string
    {
        return match (true) {
            is_array($value), $value instanceof \DateTimeInterface => $value,
            $value instanceof \Throwable => $this->describeThrowable($value),
            $value instanceof \JsonSerializable => $this->serialize($value),
            $value instanceof \Stringable => $this->stringify($value),
            default => $value::class,
        };
    }

    /**
     * @return array<int|string, array|object|scalar|null>|string
     */
    private function serialize(\JsonSerializable $value): array|string
    {
        try {
            $serialized = $value->jsonSerialize();
        } catch (\Throwable) {
            return $value::class;
        }

        return is_array($serialized) ? $serialized : ['value' => $serialized];
    }

    /**
     * @return array{class: class-string<\Throwable>, file: string, line: int}
     */
    private function describeThrowable(\Throwable $value): array
    {
        return ['class' => $value::class, 'file' => $value->getFile(), 'line' => $value->getLine()];
    }

    private function stringify(\Stringable $value): string
    {
        try {
            return (string) $value;
        } catch (\Throwable) {
            return $value::class;
        }
    }
}
