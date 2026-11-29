<?php

declare(strict_types=1);

namespace App\OAuth\Application\CommandHandler;

use App\OAuth\Application\Command\HandleOAuthCallbackDeniedCommand;
use App\OAuth\Application\DTO\HandleOAuthCallbackResponse;
use App\OAuth\Domain\Exception\MissingOAuthParametersException;
use App\OAuth\Domain\Repository\OAuthStateRepositoryInterface;
use App\Shared\Domain\Bus\Command\CommandHandlerInterface;

/**
 * Ends a flow the user refused on the provider consent screen. The single-use
 * state is consumed first. A link flow ends as "cancelled" without touching
 * the session or the provider; a sign-in flow keeps answering with the
 * missing-parameters problem.
 *
 * @psalm-api
 */
final readonly class HandleOAuthCallbackDeniedCommandHandler implements CommandHandlerInterface
{
    public const RESULT_CANCELLED = 'cancelled';

    public function __construct(
        private OAuthStateRepositoryInterface $stateRepository,
    ) {
    }

    public function __invoke(HandleOAuthCallbackDeniedCommand $command): void
    {
        $statePayload = $this->stateRepository->validateAndConsume(
            $command->state,
            $command->provider,
            $command->flowBindingToken,
        );

        if ($statePayload->linkUserId === null) {
            throw new MissingOAuthParametersException();
        }

        $command->setResponse(new HandleOAuthCallbackResponse(
            false,
            null,
            null,
            null,
            self::RESULT_CANCELLED,
        ));
    }
}
