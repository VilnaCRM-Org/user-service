<?php

declare(strict_types=1);

namespace App\Tests\Unit\Shared\Infrastructure\Bus\Stub;

use RuntimeException;
use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Handler\HandlerDescriptor;
use Symfony\Component\Messenger\Middleware\MiddlewareInterface;
use Symfony\Component\Messenger\Middleware\StackInterface;
use Symfony\Component\Messenger\Stamp\NoAutoAckStamp;

final class CountingTerminalMiddleware implements MiddlewareInterface
{
    private int $handled = 0;

    /**
     * @var list<Envelope>
     */
    private array $seen = [];

    private bool $fail = false;

    private bool $pending = false;

    public function failing(): self
    {
        $this->fail = true;

        return $this;
    }

    public function leavingPending(): self
    {
        $this->pending = true;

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

        return $this->pending ? $envelope->with($this->noAutoAckStamp()) : $envelope;
    }

    private function noAutoAckStamp(): NoAutoAckStamp
    {
        return new NoAutoAckStamp(new HandlerDescriptor(static fn (): null => null));
    }
}
