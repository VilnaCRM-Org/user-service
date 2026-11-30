<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\Shared\Domain\Bus\Command\CommandInterface;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\MutationInputValidator;
use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Entity\UserInterface;
use App\User\Domain\Exception\EmailChangeTokenNotFoundException;

/**
 * Shared flow of the token-only e-mail change mutations: validate the input,
 * consume the token atomically (it works once), load its owner and dispatch
 * the command.
 */
abstract readonly class AbstractEmailChangeTokenMutationResolver implements
    MutationResolverInterface
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private GetUserQueryHandlerInterface $getUserQueryHandler,
        private MutationInputValidator $validator,
    ) {
    }

    /**
     * @param array<string,string> $context
     */
    #[\Override]
    public function __invoke(?object $item, array $context): ?object
    {
        $token = $context['args']['input']['token'] ?? null;

        $this->validator->validate($this->createInput($token));

        $request = $this->consumeRequest((string) $token)
            ?? throw new EmailChangeTokenNotFoundException();
        $user = $this->getUserQueryHandler->handle($request->getUserID());

        $this->commandBus->dispatch($this->createCommand($user, $request));

        return $user;
    }

    abstract protected function createInput(?string $token): object;

    abstract protected function consumeRequest(string $token): ?EmailChangeRequest;

    abstract protected function createCommand(
        UserInterface $user,
        EmailChangeRequest $request
    ): CommandInterface;
}
