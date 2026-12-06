<?php

declare(strict_types=1);

namespace App\Shared\Application\Factory;

use Symfony\Component\Messenger\Envelope;
use Symfony\Component\Messenger\Stamp\DelayStamp;
use Symfony\Component\Messenger\Stamp\StampInterface;

/**
 * Wraps a message that another worker holds so that it is delivered again after the lease.
 *
 * The envelope is new, so the delivery that created it does not spend a retry of the message.
 * Only the given stamps travel with it.
 */
final readonly class DelayedEnvelopeFactory
{
    private const MILLISECONDS_IN_SECOND = 1000;

    public function __construct(private int $leaseSeconds)
    {
    }

    public function create(object $message, StampInterface ...$stamps): Envelope
    {
        return new Envelope($message, [
            ...$stamps,
            new DelayStamp($this->leaseSeconds * self::MILLISECONDS_IN_SECOND),
        ]);
    }
}
