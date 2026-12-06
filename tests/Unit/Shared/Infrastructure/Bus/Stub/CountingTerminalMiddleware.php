<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use RuntimeException;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Middleware\MiddlewareInterface;
use Symfony\Component\Messenger\Middleware\StackInterface;

final class CountingTerminalMiddleware implements MiddlewareInterface
{
    private int $handled = 0;

    /**
     * @var list<Envelope>
     */
    private array $seen = [];

    private bool $fail = false;

    public function failing(): self
    {
        $this->fail = true;

        return $this;
    }

    public function handledCount(): int
    {
        return $this->handled;
    }

    public function firstSeen(): Envelope
    {
        return $this->seen[0];
    }

    #[\Override]
    public function handle(Envelope $envelope, StackInterface $stack): Envelope
    {
        ++$this->handled;
        $this->seen[] = $envelope;

        if ($this->fail) {
            throw new RuntimeException('handler failed');
        }

        return $envelope;
    }
}
