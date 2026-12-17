<?php

declare(strict_types=1);

namespace App\Shared\Application\Bus\Event;

use InvalidArgumentException;

/**
 * The JSON record value of a bus envelope exceeds what notification-service
 * accepts, so the consumer would skip the record silently.
 */
final class BusEnvelopeTooLargeException extends InvalidArgumentException
{
    public function __construct(int $size, int $limit)
    {
        parent::__construct(sprintf(
            'Bus envelope record is %d bytes; the limit is %d bytes.',
            $size,
            $limit
        ));
    }
}
