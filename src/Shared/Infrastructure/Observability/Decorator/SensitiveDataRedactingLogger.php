<?php

declare(strict_types=1);

namespace App\Shared\Infrastructure\Observability\Decorator;

use App\Shared\Infrastructure\Observability\Processor\SensitiveDataRedactionProcessor;
use Psr\Log\LoggerInterface;
use Psr\Log\LoggerTrait;

final class SensitiveDataRedactingLogger implements LoggerInterface
{
    use LoggerTrait;

    public function __construct(
        private readonly LoggerInterface $inner,
        private readonly SensitiveDataRedactionProcessor $processor
    ) {
    }

    /**
     * @param string $level
     * @param array<int|string, array|object|scalar|null> $context
     */
    #[\Override]
    public function log($level, string|\Stringable $message, array $context = []): void
    {
        $this->inner->log(
            $level,
            $this->processor->scrub((string) $message),
            $this->processor->redact($context)
        );
    }
}
