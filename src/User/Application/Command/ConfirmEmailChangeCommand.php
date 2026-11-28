<?php

declare(strict_types=1);

namespace App\User\Application\Command;

use App\Shared\Domain\Bus\Command\CommandInterface;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;

final readonly class ConfirmEmailChangeCommand implements CommandInterface
{
    public function __construct(
        public UserInterface $user,
        public EmailChangeRequest $request,
    ) {
    }
}
