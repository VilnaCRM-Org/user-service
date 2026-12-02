<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Domain\Bus\Command\CommandInterface;
use App\User\Application\Factory\CancelEmailChangeCommandFactoryInterface;
use App\User\Application\MutationInput\CancelEmailChangeMutationInput;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;

final readonly class CancelEmailChangeMutationResolver extends
    AbstractEmailChangeTokenMutationResolver
{
    public function __construct(
        private EmailChangeRequestRepositoryInterface $requestRepository,
        CommandBusInterface $commandBus,
        GetUserQueryHandlerInterface $getUserQueryHandler,
        MutationInputValidator $validator,
        private CancelEmailChangeCommandFactoryInterface $commandFactory
    ) {
        parent::__construct($commandBus, $getUserQueryHandler, $validator);
    }

    #[\Override]
    protected function createInput(?string $token): object
    {
        return new CancelEmailChangeMutationInput($token);
    }

    #[\Override]
    protected function consumeRequest(string $token): ?EmailChangeRequest
    {
        return $this->requestRepository->consumeByCancellationToken($token);
    }

    #[\Override]
    protected function createCommand(
        UserInterface $user,
        EmailChangeRequest $request
    ): CommandInterface {
        return $this->commandFactory->create($user, $request);
    }
}
